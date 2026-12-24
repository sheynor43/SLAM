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
    change_approach_rate, mods_for,
};
use slam_osu::statistics::{adjusted_display_difficulty, round_bpm};
use slam_osu::{Difficulty, RulesProfile};
use slam_play::input::Input;
use slam_play::menu_overlay::MenuCues;
use slam_play::{
    Bindings, LiveInput, Offsets, PlaySession, PlaySnapshot, PlayState, PlayfieldLayout,
};
use slam_render::atlas::{Atlas, AtlasRegion};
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
use crate::songs::{FolderChange, SkinViews, SongFiles, SongsLink};

mod draw_rate;
pub(crate) mod live;
pub use live::play_options;

use language::{LanguageSwap, LanguageViews};
use live::{AppliedUpdateRate, AppliedVolumes, Volumes};
use output::{DeviceList, DeviceViews, OutputLink, Request};
use scale_motion::ScaleMotion;
mod keybinds;
pub(crate) mod language;
mod main_menu;
mod menu_music;
pub(crate) mod mod_panel;
mod mod_presets;
pub(crate) mod mod_settings;
pub mod next_track;
pub mod queue;
mod scale_motion;
mod sound_watch;
mod sounds_page;
mod ui_sounds;
use menu_music::{MenuMusic, Picked, Want};
use next_track::{NextTrack, PlayerCommand};
mod file_assoc;
mod hud_editor;
mod hud_layouts;
mod notifications;
mod otd;
pub use otd::Demo as TabletDemo;
mod output;
pub(crate) mod player_loader;
pub(crate) mod results;
pub(crate) mod rows;
mod skin_builder;
mod skin_keys;
mod skin_manage;
mod toolbar;
mod updates;

pub use draw_rate::DrawRateSwitch;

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

pub const USAGE: &str = "usage: slam-app [--songs DIR] [FILE...]\n\
                         slam-app [bench|click|click-analyze|play|i18n] ...\n\
                         without a command, opens the window with the main menu; --songs is \
                         the folder of beatmap sets (as stable's Songs) and overrides \
                         paths.songs of slam.toml; each FILE (.osz, .olz, .osk, .osr, \
                         .slamhud) is imported as if dropped on the window";

/// Textures of the draw thread: the white square, the glyph pages and the song select's
/// backgrounds.
const MAX_TEXTURES: usize = 16
    + MAX_BACKGROUNDS as usize
    + crate::thumbnails::MAX_HANDLES as usize
    + crate::menu_cursor::MAX_CURSOR_TEXTURES as usize
    + crate::ranking_skin::MAX_RANKING_TEXTURES as usize
    + crate::skin_preview::MAX_PREVIEW_TEXTURES as usize;
/// Rectangles of one frame: the buttons or rows of up to two layers (each a few layers deep,
/// ADR-0136), the FPS counter's
/// box, two backgrounds of each layer and the intro's
/// rifts and sparks (ADR-0256).
const MAX_SHAPES: usize = 1024
    + 800
    + crate::play::fps::MAX_FPS_SHAPES
    + 1
    + 2 * MAX_LAYERS
    + 1
    + crate::menu_cursor::MAX_MENU_CURSOR_SHAPES
    + crate::skin_preview::MAX_PREVIEW_TRANSITION_SHAPES
    + slam_ui::results::stable::MAX_STABLE_SPRITES
    + slam_ui::results::stable::MAX_HEALTH_SEGMENTS
    + 16
    + MAX_VOLUME_SHAPES
    + 256;
/// Outlined glyphs of the startup intro's title (ADR-0114).
const MAX_INTRO_OUTLINES: usize = 64;
/// How long the music fades at the exit (ADR-0257).
const LEAVE_MUSIC_MS: f64 = 1_200.0;
/// Where the main menu draws its logo now, centre and size: moved with the pointer and
/// beating, so that the intro hands it over and the exit takes it without a jump.
fn shown_logo(menu: &slam_ui::menu::MenuSnapshot, map: &Affine) -> ([f32; 2], f32) {
    (
        map.apply(menu.logo_centre),
        menu.logo_size * menu.logo.scale,
    )
}

/// Where the difficulty at `at` of `old` is in `new`, by its file: a new list may have it
/// under another number. `None` once it is gone.
fn moved_to(old: &SongFiles, new: &SongFiles, at: (usize, usize)) -> Option<(usize, usize)> {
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

/// The longest the startup intro waits for the menu's background (ADR-0256).
const INTRO_MAX_WAIT_NS: u64 = 1_500_000_000;
/// Glyph sprites of one frame: the texts of up to two layers and the FPS counter.
const MAX_GLYPH_SPRITES: usize = 8192 + MAX_FPS_GLYPHS + MAX_VOLUME_GLYPHS + 4096;
/// How long the draw thread waits for the glyphs before the first frame.
const GLYPH_WARM_TIMEOUT: Duration = Duration::from_secs(1);
/// How long the window must stay still before a size, display or position it reported
/// is saved (ADR-0073).
const WINDOW_SAVE_DELAY_NS: u64 = 500_000_000;

// USB HID usage ids, as `SDL_Scancode`.
const KEY_ENTER: u16 = 40;
const KEY_ESCAPE: u16 = 41;
const KEY_A: u16 = 4;
const KEY_C: u16 = 6;
const KEY_F: u16 = 9;
const KEY_R: u16 = 21;
const KEY_V: u16 = 25;
const KEY_X: u16 = 27;
const KEY_BACKSPACE: u16 = 42;
const KEY_F1: u16 = 58;
const KEY_F2: u16 = 59;
const KEY_F3: u16 = 60;
/// F10, with Shift the menu key's chord; and the menu key itself.
const KEY_F10: u16 = 67;
const KEY_APPLICATION: u16 = 101;
const KEY_F4: u16 = 61;
const KEY_F5: u16 = 62;
const KEY_TAB: u16 = 43;
const KEY_SPACE: u16 = 44;
const KEY_HOME: u16 = 74;
const KEY_DELETE: u16 = 76;
const KEY_PAGE_UP: u16 = 75;
const KEY_END: u16 = 77;
const KEY_PAGE_DOWN: u16 = 78;
const KEY_RIGHT: u16 = 79;
const KEY_LEFT: u16 = 80;
const KEY_DOWN: u16 = 81;
const KEY_UP: u16 = 82;
const KEY_KEYPAD_ENTER: u16 = 88;
const KEY_LEFT_CTRL: u16 = 224;
const KEY_LEFT_SHIFT: u16 = 225;
const KEY_LEFT_ALT: u16 = 226;
const KEY_RIGHT_CTRL: u16 = 228;
const KEY_RIGHT_SHIFT: u16 = 229;
const KEY_RIGHT_ALT: u16 = 230;

/// The keys of the mod select's hotkeys, by key row, as lazer's sequential hotkey handler maps
/// them: the top letter row is the first column, the home row the second (the third column,
/// conversion, has none). Keys are USB HID scancodes.
const MOD_HOTKEY_ROWS: [&[u16]; 3] = [
    // Q W E R T Y U I O P
    &[20, 26, 8, 21, 23, 28, 24, 12, 18, 19],
    // A S D F G H J K L
    &[4, 22, 7, 9, 10, 11, 13, 14, 15],
    // Z X C V B N M
    &[29, 27, 6, 25, 5, 17, 16],
];

/// The setting a selected mod shows after its acronym, as lazer's `ExtendedIconInformation`:
/// a speed off the default, or the approach rate when it is the only setting Difficulty
/// Adjust changes. Does not allocate.
fn tile_detail(m: &Mod) -> TileDetail {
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

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Mods/Input/ClassicModHotkeyHandler.cs (mod_type_lookup)
/// Stable's mod keys (ADR-0155): Q W E, A S D F G, Z V; a key of two mods steps between
/// them. Mods SLAM lacks (Flashlight, Blinds, Cinema) are left out.
const CLASSIC_MOD_HOTKEYS: [(u16, &[&str]); 9] = [
    (20, &["EZ"]),
    (26, &["NF"]),
    (8, &["HT", "DC"]),
    (4, &["HR"]),
    (22, &["SD", "PF"]),
    (7, &["DT", "NC"]),
    (9, &["HD", "TC"]),
    (29, &["RX"]),
    (25, &["AT"]),
];

/// The song select input of a mod hotkey.
/// The least height of a full-plate thumbnail in pixels: the plate is wide and sharp
/// enough only from here (ADR-0174).
const FULL_THUMB_MIN_HEIGHT: u32 = 128;

fn mod_hotkey(scancode: u16) -> Option<SongSelectInput> {
    MOD_HOTKEY_ROWS
        .iter()
        .enumerate()
        .find_map(|(column, row)| {
            let index = row.iter().position(|&key| key == scancode)?;
            Some(SongSelectInput::ModHotkey { column, index })
        })
}

/// The Conversion column without Classic, for the stable profile (ADR-0150). Must stay in step
/// with `mods_for(ModType::Conversion)`; a test checks that.
const CONVERSION_WITHOUT_CLASSIC: &[&str] = &["DA", "MR"];

/// The columns of the mod select panel: lazer's mod types, with the mods SLAM has and the
/// profile offers.
pub fn mod_columns(profile: RulesProfile) -> ModColumns {
    [
        mods_for(ModType::DifficultyReduction),
        mods_for(ModType::DifficultyIncrease),
        mods_for(ModType::Automation),
        match profile {
            RulesProfile::Lazer => mods_for(ModType::Conversion),
            RulesProfile::Stable => CONVERSION_WITHOUT_CLASSIC,
        },
        mods_for(ModType::Fun),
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
const SELECTED_MODS_CAPACITY: usize = 16;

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

/// What the draw thread needs to draw a screen.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum ScreenView {
    Menu(MenuSnapshot),
    SongSelect(SongSelectSnapshot),
    /// The play of this id, drawn from [`ShellSnapshot::play`]. Only while it is on top:
    /// a play going out leaves at once instead of sliding with a stale snapshot.
    Play(u64),
    Results(ResultsSnapshot),
    /// The screen before play; its card is [`ShellSnapshot::loader_card`].
    Loader(slam_ui::player_loader::LoaderFrame),
    /// The skin builder (ADR-0193), its previews' images and the update tick that made it.
    SkinBuilder {
        frame: slam_ui::skin_builder::BuilderFrame,
        images: skin_builder::PreviewImages,
        thumbs: std::sync::Arc<[crate::menu_cursor::SkinImage]>,
        seq: u32,
    },
    /// The HUD layouts (ADR-0195).
    HudLayouts(slam_ui::hud_screen::HudFrame),
    /// The HUD layout editor (ADR-0252), the places of its elements for the picture, and
    /// the gameplay ms the picture is held at.
    HudEditor {
        frame: slam_ui::hud_editor::EditorFrame,
        places: Option<Arc<crate::hud_preview::Places>>,
        at_ms: Option<f64>,
    },
}

/// The settings panel as drawn (ADR-0095). Its snapshot is large (roughly 1 KB), but it is
/// written every tick the panel shows: a box would allocate on the update thread.
#[derive(Clone, Debug)]
pub struct PanelView {
    pub settings: SettingsSnapshot,
    /// How far the panel is in: 0 out of sight, 1 fully in.
    pub openness: f32,
}

#[derive(Clone, Debug)]
pub struct LayerSnapshot {
    pub view: ScreenView,
    pub pose: Pose,
}

/// The visible screens, bottom first.
#[derive(Clone, Debug, Default)]
pub struct ShellSnapshot {
    /// The tour's last capture: its count and name (`crate::tour`).
    pub tour: (u32, &'static str),
    pub layers: [Option<LayerSnapshot>; MAX_LAYERS],
    /// The play, while its screen is shown; too large for a layer (ADR-0044).
    pub play: PlaySnapshot,
    /// How far the play has gone out after the player left it, 0 to 1 (ADR-0249): its
    /// last picture stays up for the first part of the storyboard and goes to black.
    pub play_exit: f32,
    /// The play came out of the screen before play in its intro: its background's dim
    /// there (ADR-0249), shown before its scene is in.
    pub play_soft_start: Option<f32>,
    /// Whether plays show their table of scores.
    pub leaderboard: bool,
    /// Where the music is in the beatmap the HUD pictures show, while they go with it.
    pub preview_music: Option<f64>,
    /// The FPS counter's settings, in force or being edited (ADR-0060).
    pub fps: FpsDisplay,
    /// The song select's background (ADR-0066).
    pub background: BackgroundTarget,
    /// The thumbnails of the song list's rows (ADR-0127).
    pub thumbnails: crate::thumbnails::ThumbSnapshot,
    /// Dim of the background, 0 ..= 1: the song select's (ADR-0098), or the theme's behind
    /// the main menu (ADR-0119).
    pub background_dim: f32,
    /// The main menu shows the background (ADR-0119).
    pub menu_background: bool,
    /// Strength of the menus' parallax, 0 ..= 2: 0 with it off (ADR-0132, ADR-0136).
    pub parallax: f32,
    /// How far the open settings panel moves the screens and the background aside, as a
    /// part of the window's width (ADR-0179, ADR-0180).
    pub aside: f32,
    /// The logo flying over the screens between two of them (ADR-0210); the screens leave
    /// out their own meanwhile.
    pub logo_flight: Option<LogoPlace>,
    /// The loading arc around that logo while the screen before play waits for the play:
    /// how visible it is and how far round it has turned (ADR-0246).
    pub logo_arc: Option<(f32, f32)>,
    /// The beat of that logo when no screen under it has one: the song select's.
    pub logo_beat: Option<slam_ui::menu::LogoSnapshot>,
    /// The display lists the settings screen shows (ADR-0072).
    pub display_generation: u64,
    pub display_selection: usize,
    /// Generation of the layout and language the interface is showing (ADR-0223).
    pub language_switch: u64,
    /// The interface scale the menus show now, 0 before the first tick (ADR-0230): the
    /// draw side's views follow it each frame.
    pub ui_scale: f32,
    /// The settings panel over the screens, while it shows.
    pub panel: Option<PanelView>,
    /// The startup intro over everything, while it shows (ADR-0114).
    pub intro: Option<IntroSnapshot>,
    /// How long the exit has been playing (ADR-0257).
    pub leaving_ns: Option<u64>,
    /// The menu cursor drawn over everything (ADR-0124).
    pub menu_cursor: crate::menu_cursor::MenuCursorFrame,
    /// What is drawn into a part of the window (ADR-0261).
    pub scaling: crate::screen_scaling::ScalingFrame,
    /// The line round the playfield.
    pub playfield_border: crate::settings::PlayfieldBorder,
    /// The menu skin's results screen images (ADR-0158) and the tick that made them.
    pub ranking: crate::ranking_skin::RankingSkin,
    pub ranking_seq: u32,
    /// The skin preview strip's images (ADR-0210) and the tick that made them.
    pub skin_preview: crate::skin_preview::PreviewSkin,
    pub skin_preview_seq: u32,
    /// Where the active HUD layout puts the results screen's parts (ADR-0199).
    pub results_placement: slam_ui::results::ResultsPlacement,
    /// The volume overlay over the screens and the play (ADR-0145).
    pub volume: VolumeFrame,
    /// The replay toast (ADR-0154).
    pub toast: slam_ui::toast::ToastFrame,
    /// The text of a toast that carries its own (ADR-0201).
    pub toast_text: slam_ui::toast::ToastText,
    /// The window of a skin change.
    pub skin_osd: slam_ui::skin_osd::SkinOsdFrame,
    /// The line of key hints at the bottom of the screen.
    pub hints: slam_ui::key_hints::HintsFrame,
    /// The notification centre (ADR-0210), with shared prepared card geometry.
    pub notifications: Option<Arc<slam_ui::notifications::NotificationContent>>,
    pub notifications_frame: slam_ui::notifications::NotificationPanelFrame,
    /// The menus' toolbar (ADR-0168).
    pub toolbar: slam_ui::toolbar::ToolbarFrame,
    /// The texts of the playing track, for the toolbar's player (ADR-0178).
    pub now_playing: slam_ui::toolbar::NowPlayingText,
    /// The card of the screen before play (ADR-0190).
    pub loader_card: slam_ui::player_loader::LoaderCard,
}

/// The sets of the song list's rows from `first` for the thumbnail slots: only the row
/// slots are filled, the player's slots after them are left to the player.
fn song_rows_wanted(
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

/// What the player's model shows besides the picker's revision (see
/// [`ShellState::set_player_model`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PlayerView {
    opened: Option<u16>,
    selected: Option<(usize, usize)>,
    playing: Option<(usize, usize)>,
    /// The localizer's switch the texts were made in (0 without one).
    language: u64,
}

/// What the song select's filter boxes were fitted for: the choices, the collections list
/// (by identity), the scale and the language switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FilterFit {
    sort: slam_ui::song_select::SortMode,
    group: slam_ui::song_select::GroupMode,
    collection: usize,
    collections: usize,
    scale: u32,
    language: u64,
}

/// What the beatmap card's chips were measured for: the selected difficulty's statistics,
/// whose chips take one row or two, the scale and the language. Apart from [`FilterFit`], so
/// that a new difficulty does not lay the filter row's labels out again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChipFit {
    stats: Option<slam_ui::song_select::DetailStats>,
    scale: u32,
    language: u64,
}

/// The editor a requested paste belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PasteTarget {
    #[default]
    None,
    Settings,
    SongSearch,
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
    notifications: notifications::NotificationSide,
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

/// What happened to the intro since the play host last asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntroEvents {
    pub started: bool,
    pub skipped: bool,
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
            back_to_settings: false,
            layouts_request: false,
            builder_seq: 0,
            builder_request: false,
            ranking_art: None,
            settings_layout: panel_layout(width, height, &theme),
            song_select,
            songs: None,
            displays: None,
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
            notifications: notifications::NotificationSide::default(),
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
        // The default layout's results section, so that the first ticks do not read it.
        state.follow_results_section();
        state.song_select.mods_mut().set_theme(&state.theme);
        state.sync_mod_tiles();
        state.name_hint_key();
        state
    }

    /// A shell that opens with the startup intro over the menu, or with the menu coming out
    /// of black (ADR-0256); its clock starts on the first tick after `gate` is set, by the
    /// draw thread once it has shown a frame.
    pub fn with_intro(mut self, kind: IntroKind, gate: Arc<AtomicBool>) -> ShellState {
        self.intro = Some(Intro::new(kind));
        self.intro_gate = gate;
        self
    }

    /// The intro started or was skipped since the last call.
    pub fn take_intro_events(&mut self) -> IntroEvents {
        std::mem::take(&mut self.intro_events)
    }

    /// Whether the intro holds the menu's music back: until its impact (ADR-0114).
    pub fn intro_holds_music(&self, now_ns: u64) -> bool {
        self.intro.is_some_and(|intro| !intro.music_due(now_ns))
    }

    /// Whether the menu's first track may be picked now, though the intro still holds the
    /// music: its beatmap's background shows through the rifts (ADR-0256).
    fn wants_first_track(&self) -> bool {
        !self.first_track_known && !(self.files.is_empty() && self.is_scanning())
    }

    /// Whether the intro has begun, or is over.
    fn intro_began(&self) -> bool {
        self.intro.is_none_or(|intro| intro.is_started())
    }

    fn is_scanning(&self) -> bool {
        matches!(self.library_status, SongSelectStatus::Scanning { .. })
    }

    /// Whether what the rifts open onto is there: the menu with its background.
    fn is_menu_complete(&self) -> bool {
        if self.live_settings().general.menu_background == MenuBackground::None {
            return true;
        }
        // Without a library nothing picks a track.
        (self.songs.is_none() || self.first_track_known)
            && self
                .backgrounds
                .as_ref()
                .is_none_or(BackgroundPicker::is_settled)
    }

    /// Starts the intro once a frame has been shown and the menu is complete, or after
    /// [`INTRO_MAX_WAIT_NS`]: a large library or a slow disk must not hold it for long.
    fn start_intro(&mut self, now_ns: u64) {
        if self.intro.is_none_or(|intro| intro.is_started())
            || !self.intro_gate.load(Ordering::Acquire)
        {
            return;
        }
        let since = *self.intro_waits_from.get_or_insert(now_ns);
        if !self.is_menu_complete() && now_ns.saturating_sub(since) < INTRO_MAX_WAIT_NS {
            return;
        }
        if let Some(intro) = &mut self.intro {
            intro.start(now_ns);
            self.intro_events.started = intro.kind() == IntroKind::Rifts;
        }
    }

    /// Whether the intro takes `kind`: while it plays, a press skips it and nothing else
    /// reaches the screens. Once skipped, the menu shows and takes input again.
    fn intro_input(&mut self, kind: InputKind, now_ns: u64) -> bool {
        let Some(intro) = &mut self.intro else {
            return false;
        };
        // Out of black the menu takes input from the start.
        if intro.kind() == IntroKind::FadeIn {
            return false;
        }
        // The rest of the skipping tick's events go too: the text of the key that
        // skipped, say.
        if intro.skipped_at().is_some_and(|at| at != now_ns) {
            return false;
        }
        if let InputKind::Key { down: true, .. } | InputKind::MouseButton { down: true, .. } = kind
        {
            if !intro.is_skipped() {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
            }
            intro.skip(now_ns);
            self.intro_events.skipped |= intro.is_skipped();
        }
        // The modifiers and the pointer stay known for the menu after the intro.
        self.track_modifiers(kind);
        if let InputKind::MouseMove { x, y } = kind {
            self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
        }
        true
    }

    /// A shell whose song select shows the selected difficulty's length, BPM and objects
    /// (ADR-0067); the difficulty values show without it.
    pub fn with_details(mut self, details: DetailsPicker) -> ShellState {
        self.details = Some(details);
        self
    }

    /// Asks for the thumbnails of the song list's rows in view and fills `out` with the
    /// loaded ones (ADR-0127). Neither blocks nor allocates.
    fn tick_thumbnails(&mut self, out: &mut crate::thumbnails::ThumbSnapshot) {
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
    fn beatmap_details(&mut self, now_ns: u64) -> Option<BeatmapDetails> {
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

    /// Whether an install finished and the window should close to start the new build; reads
    /// once.
    pub fn take_quit_request(&mut self) -> bool {
        std::mem::take(&mut self.quit_request)
    }

    /// A shell whose screenshot hotkey asks `link`'s draw side for a frame and which shows
    /// the outcomes (ADR-0206).
    pub fn with_screenshots(mut self, link: crate::screenshots::Link) -> ShellState {
        self.screenshot_request = link.request();
        self.screenshot_encoding = link.encoding();
        self.screenshots = Some(link);
        self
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

    /// A shell whose settings screen lists the displays the window reports (ADR-0072).
    pub fn with_displays(mut self, displays: ListsLink) -> ShellState {
        self.displays = Some(displays);
        self
    }

    /// A shell that opens `data_dir` from the General section's button.
    #[cfg(test)]
    fn with_data_dir(mut self, data_dir: Option<std::path::PathBuf>) -> ShellState {
        self.data_dir = data_dir;
        self
    }

    /// Opens the data folder in the file manager; without a known folder it only warns.
    /// Opens the log of this run (`logs/slam.log` in the data folder) with the system's
    /// opener.
    fn open_log_file(&self) {
        match &self.data_dir {
            Some(dir) => crate::reveal::open_file(crate::logging::log_path(
                &dir.join(crate::logging::LOG_DIR),
                0,
            )),
            None => tracing::warn!("the data folder is unknown: no log file to open"),
        }
    }

    /// Puts every edited setting back to its default but the folders (the songs folder,
    /// the only path the settings hold), the key bindings included, and shows the new
    /// values on the open panel. The edits are committed, saved and applied as any others
    /// when the panel closes.
    fn reset_all_settings(&mut self) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        reset_all(editing);
        // The filter row on the screen behind the panel takes the default choices too.
        let choice = editing.song_select.filter_choice();
        self.song_select.set_filter_choice(&choice);
        self.filter_fit = None;
        let Some(panel) = &mut self.panel else {
            return;
        };
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        // The screen's widgets take their values from the specs: a new screen, left where
        // the old one was.
        let (scroll, pinned) = panel.screen.position();
        let mut screen = SettingsScreen::new(&self.rows.specs(settings), SECTIONS);
        self.rows.refresh(&mut screen, settings);
        skin_manage::set_picker(&self.rows, self.localizer.as_deref(), &mut screen);
        self.otd.refresh(&mut screen);
        screen.set_value_text(Arc::clone(&self.songs_folder));
        if let Some(localizer) = &self.localizer {
            screen.set_search_texts(Rows::search_texts(localizer));
        }
        screen.restore_position(scroll, pinned);
        if let Some(position) = self.settings_page_position {
            screen.restore_page(position);
        }
        *panel.screen = screen;
        self.refresh_updates();
        self.refresh_latency();
        self.refresh_offset_device();
        self.refresh_sounds();
    }

    fn open_data_folder(&self) {
        match &self.data_dir {
            Some(dir) => crate::reveal::open_folder(dir.clone()),
            None => tracing::warn!("the data folder is unknown: nothing to open"),
        }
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

    /// Measures the song select's search text for its pointer and scroll, and hands what a
    /// copy or cut selected to the clipboard.
    fn sync_song_search(&mut self) {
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
    fn refit_song_filters(&mut self) {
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

    /// A shell whose settings screen offers the output devices the backend lists (#286).
    pub fn with_devices(mut self, devices: Vec<slam_audio::DeviceInfo>) -> ShellState {
        self.rows
            .set_devices(devices, self.settings.audio.device.as_deref());
        self
    }

    /// The audio settings to list the output devices for, once after the settings screen
    /// opened (ADR-0089).
    /// Lists the output devices again if the settings screen is open (ADR-0091).
    pub fn relist_devices(&mut self) {
        if self.editing.is_some() {
            self.device_list_request = true;
        }
    }

    /// The page a Feedback row asked to open, once; the caller opens it off the update tick.
    pub fn take_feedback_request(&mut self) -> Option<crate::feedback::Kind> {
        self.feedback_request.take()
    }

    pub fn take_device_list_request(&mut self) -> Option<&crate::settings::Audio> {
        std::mem::take(&mut self.device_list_request).then_some(&self.settings.audio)
    }

    /// Offers the devices of `list` on the device row and on an open settings screen; the
    /// draw thread gets the dropdown made for the same list (ADR-0089).
    pub fn set_devices(&mut self, list: &mut DeviceList) {
        self.rows
            .set_devices(std::mem::take(&mut list.devices), list.saved.as_deref());
        self.measure_pin_menu();
        if let Some(panel) = &mut self.panel {
            let settings = self.editing.as_ref().unwrap_or(&self.settings);
            let (options, selected) = self.rows.device_choice(settings);
            panel
                .screen
                .set_dropdown(rows::device_row(), options, selected);
        }
    }

    /// The settings in force.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The input settings the input thread follows: the open settings screen's edits, else
    /// the ones in force.
    pub fn live_input(&self) -> &InputSettings {
        &self.editing.as_ref().unwrap_or(&self.settings).input
    }

    /// The settings in force with the settings screen's edits: the language switches as it
    /// is picked (ADR-0091).
    pub fn live_settings(&self) -> &Settings {
        self.editing.as_ref().unwrap_or(&self.settings)
    }

    /// The window settings in force: the settings screen's edits count at once, as lazer
    /// applies its layout settings (ADR-0072).
    pub fn live_window(&self) -> &crate::settings::model::Window {
        &self.editing.as_ref().unwrap_or(&self.settings).window
    }

    /// The options of the settings screen's rows.
    pub fn rows(&self) -> &Rows {
        &self.rows
    }

    /// The settings the player changed, to write to the file, once. Taking them is up to
    /// the update thread, which hands them to the saver thread.
    pub fn take_save_request(&mut self) -> Option<Box<Settings>> {
        self.save_request.take()
    }

    /// Puts back a request the saver could not take yet.
    pub fn requeue_save_request(&mut self, settings: Box<Settings>) {
        // A newer request wins.
        self.save_request.get_or_insert(settings);
    }

    /// Commits the edits of a settings screen still open, as closing it does.
    pub fn commit_editing(&mut self) {
        let associations = self.settings.general.file_associations;
        let _ = commit_settings(
            &mut self.settings,
            &mut self.editing,
            &mut self.save_request,
        );
        self.follow_file_associations(associations);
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

    /// "artist - title [difficulty]" of a difficulty of the song select's list.
    fn beatmap_title(&self, set: usize, difficulty: usize) -> String {
        let row = self.song_select.list().sets.get(set);
        match (row, row.and_then(|r| r.difficulties.get(difficulty))) {
            (Some(row), Some(d)) => results::title(&row.artist, &row.title, &d.version),
            _ => String::new(),
        }
    }

    /// The results of the saved score `row` of the selected difficulty, over the song select.
    /// Back returns to it; Retry plays that difficulty, as the results of a play do. Navigation.
    fn open_score(&mut self, row: &ScoreRow, now_ns: u64) -> Option<Nav<AppScreen>> {
        let (set, difficulty) = self.song_select.selected()?;
        let file = self.file(set, difficulty)?.clone();
        let localizer = self.localizer.clone()?;
        self.last_file = Some(file);
        self.last_title = self.beatmap_title(set, difficulty);
        self.last_info = self.play_info(set, difficulty);
        // Ids of viewed scores count down from the top: plays count up from zero.
        self.viewed_id = self.viewed_id.wrapping_sub(1);
        let data = results::score_data(
            self.viewed_id,
            self.last_title.clone(),
            row,
            &self.last_info,
            &crate::local_time::text_at(row.date_ms.div_euclid(1000)),
            &localizer,
        );
        let mut screen = Results::new(data);
        screen.start(now_ns);
        screen.view_saved();
        self.remember_results_map(self.viewed_id);
        self.request_score_detail(self.viewed_id, row, set, difficulty);
        self.held_results.retain(|data| Arc::strong_count(data) > 1);
        self.held_results.push(screen.share());
        Some(Nav::Push(AppScreen::Results(screen)))
    }

    /// Shows the replay file of the listed score `row` in the file manager: a thread reads
    /// the beatmap and its scores for the file's name.
    fn show_score_replay(&mut self, row: &ScoreRow) {
        let Some(dirs) = Dirs::detect() else {
            return;
        };
        let Some(map) = self
            .song_select
            .selected()
            .and_then(|(set, difficulty)| self.file(set, difficulty).cloned())
        else {
            return;
        };
        let (scores, replays, profile) = (dirs.scores(), dirs.replays(), self.rules);
        let (date, total) = (
            row.date_ms,
            i64::try_from(row.total_score).unwrap_or(i64::MAX),
        );
        let started = std::thread::Builder::new()
            .name("slam-reveal-score".to_owned())
            .spawn(
                move || match crate::scores::replay_of(&scores, &map, profile, date, total) {
                    Some(name) => crate::reveal::reveal(replays.join(name)),
                    None => tracing::warn!("scores: the score's replay is not known any more"),
                },
            );
        if let Err(e) = started {
            tracing::warn!("scores: cannot start the thread: {e}");
        }
    }

    /// Asks for the results detail of the saved score `row` of `set`, `difficulty`
    /// (ADR-0248): a thread reads its record and the beatmap and sends it back.
    fn request_score_detail(&mut self, id: u64, row: &ScoreRow, set: usize, difficulty: usize) {
        let Some(dirs) = Dirs::detect() else {
            return;
        };
        let Some(map) = self.file(set, difficulty).cloned() else {
            return;
        };
        let request = crate::results_detail::ScoreRequest {
            id,
            scores: dirs.scores(),
            replays: Some(dirs.replays()),
            profile: self.rules,
            date_ms: row.date_ms,
            total_score: i64::try_from(row.total_score).unwrap_or(i64::MAX),
            map,
        };
        crate::results_detail::spawn_for_score(request, self.details_tx.clone());
    }

    /// Keeps the beatmap of the results `id` (the last one asked for) for its miss
    /// previews (ADR-0249). Navigation.
    fn remember_results_map(&mut self, id: u64) {
        let Some(map) = self.last_file.clone() else {
            return;
        };
        if self.results_maps.len() >= 8 {
            self.results_maps.remove(0);
        }
        self.results_maps.push((id, map));
    }

    /// Where the loader sends the miss browser's previews (ADR-0249).
    pub fn previews_sender(&self) -> std::sync::mpsc::Sender<crate::miss_preview::PreviewMessage> {
        self.previews_tx.clone()
    }

    /// Follows the miss the open browser shows (ADR-0249): asks for its preview when it
    /// changes, or lets the saved cursor play when its play has no replay to play again.
    pub fn want_preview(&mut self, now_ns: u64) {
        let AppScreen::Results(results) = self.stack.top_mut() else {
            self.preview_asked = None;
            self.preview_request = None;
            return;
        };
        let Some(browser) = results.browser() else {
            self.preview_asked = None;
            self.preview_request = None;
            return;
        };
        let id = results.data().id;
        let selected = browser.selected;
        if self
            .preview_asked
            .is_some_and(|(_, of, miss)| of == id && miss == selected)
        {
            return;
        }
        let Some(miss) = results.detail().and_then(|d| d.misses.get(selected)) else {
            return;
        };
        let miss_ms = miss.target_ms;
        let cursor = slam_ui::results::preview::PreviewSource::Cursor {
            span: match (miss.trajectory.first(), miss.trajectory.last()) {
                (Some(a), Some(b)) => [a.time - miss_ms, b.time - miss_ms],
                _ => [0.0, 0.0],
            },
        };
        let mods: Vec<String> = results
            .data()
            .mods
            .iter()
            .map(|m| m.as_str().to_owned())
            .collect();
        let replay = self
            .results_replays
            .iter()
            .find(|(of, _)| *of == id)
            .map(|(_, path)| path.clone());
        let map = self
            .results_maps
            .iter()
            .find(|(of, _)| *of == id)
            .map(|(_, path)| path.clone());
        let autoplay = mods.iter().any(|m| m == "AT");
        match map.filter(|_| replay.is_some() || autoplay) {
            Some(map) => {
                self.preview_next += 1;
                self.preview_asked = Some((self.preview_next, id, selected));
                self.preview_request = Some(crate::miss_preview::PreviewRequest {
                    id: self.preview_next,
                    map,
                    replay,
                    mods,
                    profile: self.rules,
                    miss_ms,
                });
                results
                    .set_preview_source(slam_ui::results::preview::PreviewSource::Loading, now_ns);
            }
            None => {
                self.preview_asked = Some((0, id, selected));
                self.preview_request = None;
                results.set_preview_source(cursor, now_ns);
            }
        }
    }

    /// The preview request to send, if any.
    pub fn take_preview_request(&mut self) -> Option<crate::miss_preview::PreviewRequest> {
        self.preview_request.take()
    }

    /// Puts back a request the loader had no room for: sent on the next tick.
    pub fn return_preview_request(&mut self, request: crate::miss_preview::PreviewRequest) {
        if self.preview_asked.is_some_and(|(id, ..)| id == request.id) {
            self.preview_request = Some(request);
        }
    }

    /// The next preview the loader sent, if any.
    pub fn poll_preview(&mut self) -> Option<crate::miss_preview::PreviewMessage> {
        self.previews_rx.try_recv().ok()
    }

    /// Whether preview `id` is the one the browser waits for.
    pub fn preview_wanted(&self, id: u64) -> bool {
        id != 0 && self.preview_asked.is_some_and(|(asked, ..)| asked == id)
    }

    /// Preview `id`, covering `span` (ms from the miss), went to the draw thread: the
    /// browser shows it.
    pub fn preview_ready(&mut self, id: u64, span: [f64; 2], now_ns: u64) {
        if self.preview_wanted(id)
            && let AppScreen::Results(results) = self.stack.top_mut()
        {
            results.set_preview_source(
                slam_ui::results::preview::PreviewSource::Ready { id, span },
                now_ns,
            );
        }
    }

    /// Preview `id` could not be made: the saved cursor plays instead.
    pub fn preview_failed(&mut self, id: u64, now_ns: u64) {
        if !self.preview_wanted(id) {
            return;
        }
        let AppScreen::Results(results) = self.stack.top_mut() else {
            return;
        };
        let Some(browser) = results.browser() else {
            return;
        };
        let Some(miss) = results
            .detail()
            .and_then(|d| d.misses.get(browser.selected))
        else {
            return;
        };
        let span = match (miss.trajectory.first(), miss.trajectory.last()) {
            (Some(a), Some(b)) => [a.time - miss.target_ms, b.time - miss.target_ms],
            _ => [0.0, 0.0],
        };
        results.set_preview_source(
            slam_ui::results::preview::PreviewSource::Cursor { span },
            now_ns,
        );
    }

    /// Where the loader sends the results details of passed plays (ADR-0248).
    pub fn details_sender(&self) -> std::sync::mpsc::Sender<crate::results_detail::DetailMessage> {
        self.details_tx.clone()
    }

    /// Takes the results details built off the update thread (ADR-0248): a screen showing
    /// their play gets its own; a play's that comes before its screen waits for it.
    pub fn take_results_details(&mut self, now_ns: u64) {
        while let Ok(message) = self.details_rx.try_recv() {
            let crate::results_detail::DetailMessage { id, detail, replay } = message;
            if let Some(path) = replay {
                if self.results_replays.len() >= 8 {
                    self.results_replays.remove(0);
                }
                self.results_replays.push((id, path));
            }
            let mut shown = false;
            for screen in self.stack.iter_mut() {
                if let AppScreen::Results(results) = screen
                    && results.data().id == id
                {
                    results.set_detail(Arc::clone(&detail), now_ns);
                    shown = true;
                }
            }
            if !shown {
                self.pending_detail = Some((id, detail));
            }
        }
    }

    /// The mapper and the star rating of a difficulty of the song select's list.
    fn play_info(&self, set: usize, difficulty: usize) -> results::PlayInfo {
        let row = self.song_select.list().sets.get(set);
        let diff = row.and_then(|r| r.difficulties.get(difficulty));
        results::PlayInfo {
            title: row.map(|r| r.title.clone()).unwrap_or_default(),
            artist: row.map(|r| r.artist.clone()).unwrap_or_default(),
            version: diff.map(|d| d.version.clone()).unwrap_or_default(),
            rules: self.rules,
            creator: row.map(|r| r.creator.clone()).unwrap_or_default(),
            stars: diff.and_then(|d| d.stars),
            difficulty: None,
            rate: 1.0,
        }
    }

    /// The mods the mod select has selected.
    pub fn selected_mods(&self) -> &ModSet {
        &self.selected_mods
    }

    /// A toggle of the mod select panel: the active tiles in column order, as lazer's overlay
    /// has them, make the new selection (which drops what the added mod conflicts with); then
    /// every tile shows what is selected. Does not allocate.
    fn toggle_mod(&mut self, column: usize, index: usize) {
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
    fn deselect_mods(&mut self) {
        self.selected_mods.apply_selection(&[]);
        self.sync_mod_flags();
    }

    /// Ctrl+Up/Down: the speed of the selection by `delta` (ADR-0056). A play being
    /// prepared has taken the mods already, so nothing changes while it loads.
    fn change_mod_speed(&mut self, delta: f64) {
        if self.loading {
            return;
        }
        self.speed_hotkeys
            .change_speed(&mut self.selected_mods, delta);
        self.sync_mod_flags();
    }

    /// Ctrl+F3/F4: the approach rate by `delta` from the selected difficulty's (ADR-0056);
    /// not while a play loads.
    fn change_approach_rate(&mut self, delta: f64) {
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

    fn sync_mod_flags(&mut self) {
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
    fn rebuild_setting_rows(&mut self) {
        let mods = self.song_select.mods();
        let open = mods
            .customisation()
            .open_tile()
            .filter(|_| mods.customisation().is_expanded())
            .and_then(|(c, i)| mods.columns()[c].get(i).copied());
        self.build_setting_rows(open);
    }

    /// Gives the settings the rows of the selected mod `acronym` (none: no rows).
    fn build_setting_rows(&mut self, acronym: Option<&str>) {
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
    fn rows_key(&self) -> (usize, usize, usize) {
        let (set, difficulty) = self.song_select.selected().unwrap_or((usize::MAX, 0));
        (
            set,
            difficulty,
            Arc::as_ptr(&self.files).cast::<()>() as usize,
        )
    }

    /// The settings panel changed a row (`Some`) or reset it (`None`): writes it to the mod.
    fn apply_setting(&mut self, row: usize, value: Option<SettingValue>) {
        if self.loading {
            return;
        }
        let Some(target) = self.setting_rows.target(row) else {
            return;
        };
        let state = value.map_or_else(|| target.kind.default_state(), mod_settings::state_of);
        self.selected_mods.set_setting_state(
            target.acronym,
            target.key,
            state,
            &mut self.slider_bounds,
        );
        self.sync_mod_flags();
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

    pub fn finish_loading(&mut self, now_ns: u64, started: Option<u64>) {
        self.set_loading(false);
        if let Some(id) = started {
            let play = AppScreen::Play(id);
            if matches!(self.stack.top(), AppScreen::Loader(_)) {
                self.replace_loader(play, now_ns);
                return;
            }
            self.soft_start = None;
            let nav = if matches!(self.stack.top(), AppScreen::Results(_)) {
                Nav::Replace(play)
            } else {
                Nav::Push(play)
            };
            // A full stack cannot happen from the song select or the results: the play
            // would be unreachable then, so the shell's depth leaves room for it.
            self.navigate_screens(nav, now_ns);
        } else if matches!(self.stack.top(), AppScreen::Loader(_)) {
            // Not started: back to the song select.
            self.commit_loader_now();
            self.navigate_screens(Nav::Pop, now_ns);
        }
    }

    /// Whether a play is the top screen.
    pub fn playing(&self) -> bool {
        matches!(self.stack.top(), AppScreen::Play(_))
    }

    /// Applies `nav` at `now_ns` with the storyboard of the pair of screens, if it has one,
    /// and flies the logo between them (ADR-0210). Navigation: allocates what the screens do.
    fn navigate_screens(&mut self, nav: Nav<AppScreen>, now_ns: u64) -> Navigated {
        let from_settings = matches!(nav, Nav::Pop)
            && matches!(
                self.stack.top(),
                AppScreen::SkinBuilder(_) | AppScreen::HudLayouts(_)
            );
        let from = ScreenKind::of(self.stack.top());
        let to = match &nav {
            Nav::Push(screen) | Nav::Replace(screen) => ScreenKind::of(screen),
            Nav::Pop => match self.stack.depth().checked_sub(2) {
                Some(_) => self.below_top_kind(),
                None => ScreenKind::Other,
            },
            Nav::Exit => ScreenKind::Other,
        };
        let mut board = storyboard(from, to);
        // SLAM's menu needs the time to fly apart (ADR-0260).
        if (from, to) == (ScreenKind::Play, ScreenKind::SongSelect)
            && self.play_menu
            && self.theme.animations == slam_ui::theme::Animations::Full
            && self.live_settings().gameplay.pause_menu_style
                == crate::settings::PauseMenuStyle::Slam
        {
            board = Some(slam_ui::choreography::PLAY_SCATTER_MS);
        }
        // Where the logo starts, read before the screens change.
        let corner = LogoPlace {
            centre: self.song_layout.logo_centre,
            size: self.song_layout.logo_size,
            opacity: 1.0,
        };
        let menu_logo = |state: &ShellState| match state.stack.top() {
            AppScreen::Menu(menu) => {
                let shown = menu.snapshot(&state.layout, now_ns);
                Some(LogoPlace {
                    centre: shown.logo_centre,
                    size: shown.logo_size,
                    opacity: 1.0,
                })
            }
            _ => None,
        };
        // Where the screen before play holds the logo (ADR-0246).
        let held = self.loader_layout().map(|layout| layout.logo_place());
        let start = if from == ScreenKind::Menu {
            menu_logo(self)
        } else {
            held.or(Some(corner))
        };
        let navigated = match board {
            Some(ms) => {
                let length = self
                    .theme
                    .transition_ns(Theme::ns(ms * slam_ui::choreography::STORYBOARD_TIME_SCALE));
                let navigated = self.stack.navigate_choreographed(nav, now_ns, length);
                if navigated == Navigated::Stay {
                    self.storyboard_ms = ms;
                }
                navigated
            }
            None => self.stack.navigate(nav, now_ns),
        };
        // The builder and the layouts open from the settings: closed, they give the panel
        // back where it was.
        if navigated == Navigated::Stay
            && from_settings
            && std::mem::take(&mut self.back_to_settings)
        {
            self.open_settings(now_ns);
        }
        // A logo still flying turns back from where it is (ADR-0236).
        let in_flight = self
            .logo_flight
            .filter(|f| !f.is_done(now_ns))
            .map(|f| f.place(now_ns));
        let start = in_flight.or(start);
        // Where a flight out of the corner starts: the corner, or where the logo is.
        let from_corner = in_flight.unwrap_or(corner);
        // A flight turned back sets off at once, without the storyboard's wait.
        let wait = |ms: f32| if in_flight.is_some() { 0.0 } else { ms };
        if navigated != Navigated::Stay {
            return navigated;
        }
        self.logo_flight = None;
        let back_to_corner = from == ScreenKind::Loader && to == ScreenKind::SongSelect;
        if (board.is_none() && !back_to_corner)
            || self.theme.animations != slam_ui::theme::Animations::Full
        {
            return navigated;
        }
        let at = |ms: f32| {
            self.theme
                .transition_ns(Theme::ns(ms * slam_ui::choreography::STORYBOARD_TIME_SCALE))
        };
        let [width, height] = self.size;
        let flight = match (from, to, start) {
            // The logo shrinks into the corner while the buttons fly off
            // (`storyboard-menu.png`, 90 to 450 ms).
            (ScreenKind::Menu, ScreenKind::SongSelect, Some(from)) => Some(LogoFlight::new(
                from,
                corner,
                now_ns + at(wait(90.0)),
                0,
                at(360.0),
            )),
            (ScreenKind::SongSelect, ScreenKind::Menu, _) => menu_logo(self).map(|to| {
                LogoFlight::new(
                    from_corner,
                    to,
                    now_ns,
                    0,
                    at(slam_ui::choreography::SONG_SELECT_TO_MENU_MS * 0.8),
                )
            }),
            // Pressed, the logo pulses, then rises out of the corner and shrinks to its
            // place over the card, or small in the middle without the screen
            // (`storyboard-play.png`, `storyboard-direct.png`); the screen holds it there.
            (ScreenKind::SongSelect, ScreenKind::Loader | ScreenKind::Play, _) => {
                let target = self.loader_layout().map_or(
                    LogoPlace {
                        centre: [width / 2.0, height / 2.0],
                        size: corner.size * 0.5,
                        opacity: 0.0,
                    },
                    |layout| layout.logo_place(),
                );
                Some(LogoFlight::new(
                    from_corner,
                    target,
                    now_ns,
                    at(wait(100.0)),
                    at(350.0),
                ))
            }
            // Out of a play or its results the logo comes in from beyond its corner, once the
            // list has begun to gather (ADR-0260).
            (ScreenKind::Play | ScreenKind::Results, ScreenKind::SongSelect, _) => {
                let beyond = LogoPlace {
                    centre: [
                        corner.centre[0] + corner.size * 0.45,
                        corner.centre[1] + corner.size * 0.45,
                    ],
                    size: corner.size * 0.6,
                    opacity: 0.0,
                };
                Some(LogoFlight::new(
                    in_flight.unwrap_or(beyond),
                    corner,
                    now_ns + at(wait(120.0)),
                    0,
                    at(520.0),
                ))
            }
            // Back from the screen before play: the logo flies home to the corner.
            (ScreenKind::Loader, ScreenKind::SongSelect, _) => Some(LogoFlight::new(
                in_flight.or(held).unwrap_or(corner),
                corner,
                now_ns,
                0,
                at(350.0),
            )),
            _ => None,
        };
        self.logo_flight = flight;
        navigated
    }

    /// The kind of the screen under the top one.
    fn below_top_kind(&self) -> ScreenKind {
        self.stack
            .below_top()
            .map_or(ScreenKind::Other, ScreenKind::of)
    }

    /// The play screen goes: the results of a passed play take its place, else the song
    /// select is back. Navigation.
    pub fn leave_play(&mut self, now_ns: u64, results: Option<ResultsData>) {
        if self.playing() {
            // Navigation: the data nobody else holds goes now.
            self.held_results.retain(|data| Arc::strong_count(data) > 1);
            self.navigate_screens(after_play(results), now_ns);
            let pending = self.pending_detail.take();
            if let AppScreen::Results(results) = self.stack.top() {
                let id = results.data().id;
                self.remember_results_map(id);
            }
            if let AppScreen::Results(results) = self.stack.top_mut() {
                results.start(now_ns);
                if let Some((id, detail)) = pending
                    && id == results.data().id
                {
                    results.set_detail(detail, now_ns);
                }
                self.held_results.push(results.share());
            }
        }
    }

    /// The pointer's last position in window points.
    pub fn cursor_points(&self) -> [f32; 2] {
        self.cursor.map(|c| c / self.pixels_per_point)
    }

    /// Follows the pointer and the modifier keys while the play has the input, so that the
    /// screen under it knows where they are when the play goes.
    pub fn follow_pointer(&mut self, events: &[InputEvent]) {
        for event in events {
            self.track_modifiers(event.kind);
            if let InputKind::MouseMove { x, y } = event.kind {
                self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
            }
        }
    }

    /// Watches for the hotkeys of the whole window while the play has the input: they
    /// reach the play too, which has no binding on them (ADR-0060).
    pub fn watch_hotkeys(&mut self, events: &[InputEvent], now_ns: u64) {
        for event in events {
            let up = match event.kind {
                InputKind::Key {
                    scancode,
                    down: false,
                } => Some(Input::Key(scancode)),
                InputKind::MouseButton {
                    button,
                    down: false,
                } => Some(Input::Mouse(button)),
                _ => None,
            };
            if up.is_some() && up == self.practice_key {
                self.practice_key = None;
            }
            let slot = self
                .hotkey(event.kind)
                .or_else(|| self.lone_modifier(event));
            match slot {
                Some(KeySlot::ToggleFps) => self.toggle_fps(),
                Some(KeySlot::Screenshot) => self.request_screenshot(),
                Some(KeySlot::ToggleLeaderboard) => self.toggle_leaderboard(),
                // The play is the host's: it asks for this after its tick.
                Some(KeySlot::Practice) => {
                    self.practice_key = match event.kind {
                        InputKind::Key { scancode, .. } => Some(Input::Key(scancode)),
                        InputKind::MouseButton { button, .. } => Some(Input::Mouse(button)),
                        _ => None,
                    };
                }
                // Not while a key row listens: the open panel takes the input then, and
                // this is only called over the play itself.
                Some(slot) => {
                    if let Some(switch) = skin_switch_of(slot) {
                        self.switch_skin(switch, now_ns);
                    }
                }
                None => {}
            }
        }
    }

    /// The hotkey of a modifier key pressed alone, at once as it goes down: with another
    /// modifier held it is a combination. The right key counts as the left one.
    fn lone_modifier(&self, event: &InputEvent) -> Option<KeySlot> {
        let InputKind::Key {
            scancode: key,
            down: true,
        } = event.kind
        else {
            return None;
        };
        if self.modifiers & !modifier_bit(key)? != 0 {
            return None;
        }
        let left = match key {
            KEY_RIGHT_CTRL => KEY_LEFT_CTRL,
            KEY_RIGHT_SHIFT => KEY_LEFT_SHIFT,
            KEY_RIGHT_ALT => KEY_LEFT_ALT,
            key => key,
        };
        let bound = |key| self.settings.hotkey(Combo::plain(Input::Key(key)));
        // A key that hits is not a hotkey, though its twin is one.
        let hits = self
            .settings
            .input
            .bindings
            .as_slice()
            .iter()
            .any(|b| b.input == Input::Key(key));
        bound(key).or_else(|| bound(left).filter(|_| !hits))
    }

    /// Whether the practice key is held over the play.
    pub fn practice_held(&self) -> bool {
        self.practice_key.is_some()
    }

    /// Lets the practice key go: its release will not be seen here (another screen or the
    /// settings panel takes the input).
    pub fn drop_practice_key(&mut self) {
        self.practice_key = None;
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
        self.lay_out_layouts(true);
        self.editor.forget_texts();
    }

    /// Whether the settings panel is open or opening, and so takes the input.
    pub fn settings_open(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.motion.is_open())
    }

    /// Whether `events` press the settings panel's hotkey.
    pub fn toggles_settings(&mut self, events: &[InputEvent]) -> bool {
        let mut modifiers = self.modifiers;
        events.iter().any(|event| {
            track(&mut modifiers, event.kind);
            hotkey_of(&self.settings, modifiers, event.kind) == Some(KeySlot::ToggleSettings)
        })
    }

    /// Whether the settings panel may open over the screen shown: not over the play
    /// itself, only its pause or fail menu (ADR-0095).
    pub fn settings_allowed(&self) -> bool {
        match self.stack.top() {
            AppScreen::Play(_) => self.play_menu,
            AppScreen::Loader(_) | AppScreen::HudEditor(_) => false,
            _ => true,
        }
    }

    /// Opens the settings panel over the screen shown, or, open, starts closing it.
    /// Allocates on opening, as a navigation.
    fn toggle_settings(&mut self, now_ns: u64) {
        if self.settings_open() {
            self.close_settings(now_ns);
        } else if self.settings_allowed() {
            self.open_settings(now_ns);
        }
    }

    /// Opens the settings panel with the settings in force to edit, or turns a closing one
    /// back. Allocates.
    fn open_settings(&mut self, now_ns: u64) {
        if std::mem::take(&mut self.presets_due) {
            self.list_presets_for(self.settings.skin.name.clone());
        }
        // A toolbar popup's edits are committed first: the panel starts from the settings
        // in force (ADR-0168).
        self.close_popup();
        if let Some(panel) = &mut self.panel {
            if !panel.motion.is_open() {
                panel.pressed_outside = false;
                panel.motion.reopen(now_ns);
                self.editing = Some(self.settings.clone());
            }
            return;
        }
        self.editing = Some(self.settings.clone());
        self.measure_hints();
        let mut screen = SettingsScreen::new(&self.rows.specs(&self.settings), SECTIONS);
        self.rows.refresh(&mut screen, &self.settings);
        skin_manage::set_picker(&self.rows, self.localizer.as_deref(), &mut screen);
        self.otd.panel_opened();
        self.otd_text_sources();
        self.otd.refresh(&mut screen);
        screen.set_value_text(Arc::clone(&self.songs_folder));
        if let Some(localizer) = &self.localizer {
            screen.set_search_texts(Rows::search_texts(localizer));
        }
        let (scroll, pinned) = self.settings_position;
        screen.restore_position(scroll, pinned);
        if let Some(position) = self.settings_page_position {
            screen.restore_page(position);
        }
        self.panel = Some(Panel {
            screen: Box::new(screen),
            motion: PanelMotion::opening(now_ns, &self.theme),
            pressed_outside: false,
        });
        self.refresh_updates();
        self.refresh_key_page();
        self.refresh_latency();
        self.refresh_offset_device();
        self.refresh_sounds();
        self.device_list_request = true;
    }

    /// Commits the edits and starts sliding the panel out; it goes when out of sight.
    fn close_settings(&mut self, now_ns: u64) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        panel.motion.close(now_ns);
        self.toolbar_drag = None;
        self.toolbar_parting = None;
        let associations = self.settings.general.file_associations;
        if commit_settings(
            &mut self.settings,
            &mut self.editing,
            &mut self.save_request,
        ) {
            self.settings_changed = true;
        }
        self.follow_file_associations(associations);
    }

    /// Whether the settings panel closed with changes since last asked: a play running takes
    /// the ones it was prepared with anew (ADR-0096).
    pub fn take_settings_changed(&mut self) -> bool {
        std::mem::take(&mut self.settings_changed)
    }

    /// The open settings panel's screen.
    pub fn settings_screen(&self) -> Option<&SettingsScreen> {
        self.panel.as_ref().map(|p| &*p.screen)
    }

    /// The window changed itself from `before` to `after` (ADR-0071, ADR-0073), each a
    /// state and a windowed position: keeps the fields it changed in the settings, and
    /// only those, so an edit of another field in the same tick stands. A new mode
    /// (Alt+Enter, F11) is saved at once, as lazer's `CycleMode` changes its `WindowMode`
    /// setting; returns whether anything else changed, which the caller saves once the
    /// window settles. Allocates for a save only: a rare action of the player, as
    /// [`ShellState::toggle_fps`]. An open settings screen's copy follows on its own, or
    /// closing the screen would undo the change.
    pub fn window_reported(
        &mut self,
        before: (WindowState, [f32; 2]),
        after: (WindowState, [f32; 2]),
    ) -> bool {
        let ((was, was_at), (state, position)) = (before, after);
        let take = |window: &mut crate::settings::model::Window| {
            if state.mode != was.mode {
                window.mode = state.mode;
            }
            if state.display != was.display {
                window.display = state.display;
            }
            if state.windowed_size != was.windowed_size {
                window.windowed_size = state.windowed_size;
            }
            if position != was_at {
                window.windowed_position = position;
            }
        };
        if let Some(editing) = &mut self.editing {
            take(&mut editing.window);
        }
        let before = self.settings.window;
        take(&mut self.settings.window);
        // A mode the window switched to by itself, new to the settings in force. Compared
        // with `was` too: while the settings screen's edit is applied, the settings in
        // force may hold another mode that no report should save again.
        if state.mode != was.mode && before.mode != state.mode {
            self.save_request = Some(Box::new(self.settings.clone()));
            return false;
        }
        before != self.settings.window
    }

    /// Keeps the window's title bar height for the windowed resolution row (ADR-0073).
    pub fn set_title_bar(&mut self, top: i32) {
        self.rows.set_title_bar(top);
    }

    /// Queues the settings in force for the file. Allocates.
    pub fn save_settings(&mut self) {
        self.save_request = Some(Box::new(self.settings.clone()));
    }

    /// Input points now map to `pixels_per_point` layout pixels.
    pub fn set_pixels_per_point(&mut self, pixels_per_point: f32) {
        self.pixels_per_point = pixels_per_point;
    }

    /// The hotkey `kind` presses with the modifiers held, if any (ADR-0095).
    fn hotkey(&self, kind: InputKind) -> Option<KeySlot> {
        hotkey_of(&self.settings, self.modifiers, kind)
    }

    /// The modifiers held.
    fn mods(&self) -> Mods {
        mods_of(self.modifiers)
    }

    /// Shows or hides the FPS counter and saves the settings, as lazer's
    /// `ToggleFPSDisplay`. An open settings screen shows the change. Allocates for the save:
    /// a rare action of the player, as navigation (ADR-0060).
    pub fn toggle_fps(&mut self) {
        let show = !self.settings.frame.show_fps;
        self.settings.frame.show_fps = show;
        if let Some(editing) = &mut self.editing {
            editing.frame.show_fps = show;
        }
        if let (Some(panel), Some(row)) = (
            &mut self.panel,
            Row::ALL.iter().position(|r| *r == Row::ShowFps),
        ) {
            panel.screen.set_toggle(row, show);
        }
        self.save_request = Some(Box::new(self.settings.clone()));
    }

    /// Shows or hides the table of scores and saves the settings, as lazer's
    /// `ToggleInGameLeaderboard`. Allocates for the save, as [`ShellState::toggle_fps`].
    fn toggle_leaderboard(&mut self) {
        let show = !self.settings.hud.leaderboard;
        self.settings.hud.leaderboard = show;
        if let Some(editing) = &mut self.editing {
            editing.hud.leaderboard = show;
        }
        self.save_request = Some(Box::new(self.settings.clone()));
    }

    /// Hides the volume overlay once it waited, saves what it changed then, and puts it
    /// into the snapshot (ADR-0145). The save allocates: once per use of the overlay.
    fn tick_volume(&mut self, now_ns: u64, snapshot: &mut ShellSnapshot) {
        self.volume.set_animation(&self.theme);
        let layout = self.volume_layout(now_ns);
        let [x, y] = self.cursor;
        self.volume.hover(x, y, &layout, now_ns);
        self.volume.tick(now_ns);
        if self.volume.take_save() {
            self.save_settings();
        }
        let style = self.live_settings().general.volume_overlay;
        let (edge, meter_style) = match style {
            slam_ui::volume::OverlayStyle::Rings => (
                slam_ui::volume::Edge::Left,
                slam_ui::volume::MeterStyle::Rings,
            ),
            slam_ui::volume::OverlayStyle::Pill => (
                slam_ui::volume::Edge::Top,
                slam_ui::volume::MeterStyle::Pill,
            ),
        };
        snapshot.volume = self.volume.frame(edge, meter_style, &self.volume_levels());
        self.refresh_toast_geometry();
        if self.toast.is_shown() {
            let layout = self
                .toast
                .layout_at(self.size[0], self.size[1], &self.theme, now_ns);
            self.toast.pointer(x, y, &layout, now_ns);
        }
        self.toast.tick(now_ns);
        snapshot.toast = self.toast.frame();
        snapshot.toast_text.clone_from(&self.toast_text);
    }

    /// Shows and records each saved replay, retaining its own file for the history.
    pub fn replay_saved(&mut self, path: PathBuf, now_ns: u64) -> Option<PathBuf> {
        self.show_file_notice(
            slam_ui::toast::REPLAY_SAVED,
            None,
            path.clone(),
            false,
            now_ns,
        );
        self.toast_path.replace(path)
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
                        self.answer_notice(self.notifications.toast_id, true);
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

    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Overlays/Mods/Input/ClassicModHotkeyHandler.cs (HandleModHotkeyPressed)
    /// Stable's mod key `scancode` as the tile it toggles (ADR-0155): the key's only mod;
    /// of two, the one after the selected one (Shift: before), none past either end, which
    /// toggles the selected one off. The panel drops the other of the two, as they exclude
    /// each other. Only the first three columns have keys, as in lazer. Does not allocate.
    fn classic_mod_hotkey(&self, scancode: u16) -> Option<SongSelectInput> {
        let (_, acronyms) = CLASSIC_MOD_HOTKEYS
            .iter()
            .find(|(code, _)| *code == scancode)?;
        let columns = self.song_select.mods().columns();
        // The key's mods in the panel, in column order, at most two.
        let mut matching = [(0, 0, false); 2];
        let mut count = 0;
        let hotkey_columns = slam_ui::song_select::mod_select::HOTKEY_COLUMNS;
        for (column, mods) in columns.iter().enumerate().take(hotkey_columns) {
            for (index, acronym) in mods.iter().enumerate() {
                if count < matching.len() && acronyms.contains(acronym) {
                    let active = self.selected_mods.get(acronym).is_some();
                    matching[count] = (column, index, active);
                    count += 1;
                }
            }
        }
        let toggle =
            |(column, index, _): (usize, usize, bool)| SongSelectInput::ModHotkey { column, index };
        match count {
            0 => None,
            1 => Some(toggle(matching[0])),
            _ => {
                let matching = &matching[..count];
                let shift = self.mods().contains(Mods::SHIFT);
                let mut current = matching.iter().position(|m| m.2).map_or(-1, |i| i as isize);
                if current < 0 && shift {
                    current = count as isize;
                }
                let next = if shift { current - 1 } else { current + 1 };
                let at = |i: isize| {
                    usize::try_from(i)
                        .ok()
                        .and_then(|i| matching.get(i).copied())
                };
                // Selecting the next drops the current; past the end, the current goes off.
                at(next).or_else(|| at(current)).map(toggle)
            }
        }
    }

    /// Whether the sound is muted by the volume overlay (ADR-0145).
    pub fn volume_muted(&self) -> bool {
        self.volume.muted()
    }

    /// Whether the volume overlay changed a level that is not saved yet; forgets it. For
    /// the window closing (ADR-0145).
    pub fn take_volume_unsaved(&mut self) -> bool {
        self.volume.take_unsaved()
    }

    /// Watches the input for the volume overlay while the play has it (ADR-0145): the
    /// play has no use for the wheel or the volume hotkeys.
    pub fn watch_volume(&mut self, events: &[InputEvent], now_ns: u64) {
        for event in events {
            self.volume_input(event.kind, now_ns);
            // The results take their own clicks; the toast still shows the file.
            self.toast_input(event.kind, now_ns);
        }
    }

    /// Where the volume overlay's meters are in the window (ADR-0145).
    fn volume_layout(&self, now_ns: u64) -> VolumeLayout {
        self.volume.redesigned_layout(
            self.live_settings().general.volume_overlay,
            self.size[0],
            self.size[1],
            &self.theme,
            now_ns,
        )
    }

    /// The levels the volume overlay shows, in `Meter::ALL` order: the settings screen's
    /// edits while it is open, so that the overlay starts from what its sliders show.
    fn volume_levels(&self) -> Levels {
        let audio = &self.live_settings().audio;
        [
            audio.hitsound_volume,
            audio.effects_volume,
            audio.master_volume,
            audio.music_volume,
        ]
    }

    /// Takes the levels the volume overlay changed from `before`: into the settings in
    /// force, the ones being edited and the open settings screen's sliders. Only the meters
    /// that changed are written, so the screen's unsaved edits of the others stay. Applied
    /// to the sound by the next tick's settings sync; saved when the overlay hides.
    fn set_volume_levels(&mut self, before: Levels, levels: Levels) {
        fn level(audio: &mut crate::settings::Audio, meter: usize) -> &mut f64 {
            match meter {
                0 => &mut audio.hitsound_volume,
                1 => &mut audio.effects_volume,
                2 => &mut audio.master_volume,
                _ => &mut audio.music_volume,
            }
        }
        const ROWS: [Row; 4] = [
            Row::HitsoundVolume,
            Row::EffectsVolume,
            Row::MasterVolume,
            Row::MusicVolume,
        ];
        for meter in 0..levels.len() {
            if levels[meter] == before[meter] {
                continue;
            }
            if !matches!(self.stack.top(), AppScreen::Play(_)) {
                self.ui_sounds.push_at(
                    crate::menu_sounds::MenuSound::SliderStep,
                    levels[meter] as f32,
                );
            }
            *level(&mut self.settings.audio, meter) = levels[meter];
            if let Some(editing) = &mut self.editing {
                *level(&mut editing.audio, meter) = levels[meter];
            }
            if let Some(panel) = &mut self.panel
                && let Some(index) = Row::ALL.iter().position(|r| *r == ROWS[meter])
            {
                panel.screen.set_slider(index, levels[meter] * 100.0);
            }
        }
    }

    /// The volume overlay's share of the input (ADR-0145), as lazer's: Alt + wheel
    /// anywhere, the wheel over a shown meter, the volume hotkeys; the pointer over it is
    /// only watched. Returns whether it took `kind`.
    fn volume_input(&mut self, kind: InputKind, now_ns: u64) -> bool {
        self.volume.set_animation(&self.theme);
        self.track_modifiers(kind);
        // A key row that listens takes every key, the volume ones too.
        let listening = self
            .panel
            .as_ref()
            .filter(|p| p.motion.is_open())
            .and_then(|p| p.screen.listening_row())
            .is_some();
        if listening {
            return false;
        }
        match kind {
            InputKind::MouseMove { x, y } => {
                self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
                let layout = self.volume_layout(now_ns);
                self.volume
                    .pointer(self.cursor[0], self.cursor[1], &layout, now_ns);
                false
            }
            // A horizontal wheel has no volume to change.
            InputKind::MouseWheel { y: 0.0, .. } => false,
            // Over the main menu's tile of links the wheel changes the link: down to the
            // next one.
            InputKind::MouseWheel { y, .. }
                if !self.mods().contains(Mods::ALT) && self.on_menu_links() =>
            {
                let layout = self.layout;
                if let AppScreen::Menu(menu) = self.stack.top_mut() {
                    menu.input(MenuInput::Wheel { notches: -y }, &layout, now_ns);
                }
                true
            }
            InputKind::MouseWheel { y, .. } => {
                let amount = f64::from(y);
                // Whole notches from a wheel, fractions from a touchpad.
                let precise = amount.fract() != 0.0;
                let before = self.volume_levels();
                let mut levels = before;
                let taken = if self.mods().contains(Mods::ALT) {
                    self.volume.adjust(&mut levels, amount, precise, now_ns);
                    true
                } else if self.notifications.panel.is_open() {
                    false
                } else {
                    let layout = self.volume_layout(now_ns);
                    let [x, y] = self.cursor;
                    if self
                        .volume
                        .wheel_over(&mut levels, amount, precise, x, y, &layout, now_ns)
                    {
                        true
                    } else if matches!(self.stack.top(), AppScreen::Menu(_))
                        && !self.settings_open()
                        && !self.toolbar.popup_open()
                        && !self.toolbar.pin_menu_open()
                        && !self.toolbar.player_open()
                        && !(self.toolbar_wanted(now_ns)
                            && self.theme.pinned_style == slam_ui::toolbar::PinnedStyle::Chips
                            && matches!(
                                self.toolbar_input_layout().target_at(x, y),
                                Some(slam_ui::toolbar::Target::Pin(_))
                            ))
                    {
                        self.volume.show(now_ns);
                        self.volume.adjust(&mut levels, amount, precise, now_ns);
                        true
                    } else {
                        false
                    }
                };
                if levels != before {
                    self.set_volume_levels(before, levels);
                }
                taken
            }
            InputKind::Key {
                scancode,
                down: true,
            }
            | InputKind::KeyRepeat { scancode } => {
                let repeat = matches!(kind, InputKind::KeyRepeat { .. });
                let pressed = InputKind::Key {
                    scancode,
                    down: true,
                };
                let step = match self.hotkey(pressed) {
                    Some(KeySlot::VolumeUp) => 1.0,
                    Some(KeySlot::VolumeDown) => -1.0,
                    // Only the volume itself repeats while held, as lazer's.
                    Some(KeySlot::VolumePrevious) if !repeat => {
                        return self.volume.step_meter(false, now_ns);
                    }
                    Some(KeySlot::VolumeNext) if !repeat => {
                        return self.volume.step_meter(true, now_ns);
                    }
                    Some(KeySlot::ToggleMute) if !repeat => {
                        self.volume.toggle_mute(now_ns);
                        if !matches!(self.stack.top(), AppScreen::Play(_)) {
                            self.ui_sounds.push(if self.volume.muted() {
                                crate::menu_sounds::MenuSound::ToggleOff
                            } else {
                                crate::menu_sounds::MenuSound::ToggleOn
                            });
                        }
                        return true;
                    }
                    Some(KeySlot::VolumePrevious | KeySlot::VolumeNext) => {
                        return self.volume.visible();
                    }
                    Some(KeySlot::ToggleMute) => return true,
                    _ => return false,
                };
                let before = self.volume_levels();
                let mut levels = before;
                self.volume.adjust(&mut levels, step, false, now_ns);
                if levels != before {
                    self.set_volume_levels(before, levels);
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
    /// screen (it has its own), in a transition and on screens without the line.
    fn hint_context(&self, now_ns: u64) -> Option<slam_ui::key_hints::HintContext> {
        use slam_ui::key_hints::HintContext;
        if self.intro.is_some()
            || self.stack.in_transition(now_ns)
            || self.panel.is_some()
            || self.notifications.panel.is_open()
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

    /// Notes a modifier key going down or up.
    fn track_modifiers(&mut self, kind: InputKind) {
        track(&mut self.modifiers, kind);
    }

    fn set_loading(&mut self, loading: bool) {
        self.loading = loading;
        self.song_select.set_status(if loading {
            SongSelectStatus::Loading
        } else {
            self.library_status
        });
    }

    pub fn stack(&self) -> &ScreenStack<AppScreen> {
        &self.stack
    }

    pub fn song_select(&self) -> &SongSelect {
        &self.song_select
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

    /// Lays the results screen out for the window, the skin's look and the active layout's
    /// results section (ADR-0199).
    fn lay_out_results(&mut self) {
        let [width, height] = self.size;
        self.results_layout =
            ResultsLayout::new_for(width, height, &self.theme, self.ranking_art.as_ref()).placed(
                self.layouts.results_placement,
                width,
                height,
            );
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
            if entered_chips {
                self.measure_pin_menu();
            }
            let [width, height] = self.size;
            self.set_size(width, height);
        }
    }

    /// The keys of a text box in the settings panel (Ctrl+A/C/X/V, Home, End, Delete, Ctrl
    /// with the arrows): what is not typing. The plain arrows, with and without Shift, go
    /// the usual way; the panel decides whether they move a caret.
    fn text_key(&self, kind: InputKind) -> Option<ScreenInput> {
        use slam_ui::widgets::{EditKey, Move};
        let (scancode, repeat) = match kind {
            InputKind::Key {
                scancode,
                down: true,
            } => (scancode, false),
            InputKind::KeyRepeat { scancode } => (scancode, true),
            _ => return None,
        };
        let mods = self.mods();
        let (ctrl, shift) = (mods.contains(Mods::CTRL), mods.contains(Mods::SHIFT));
        // In the settings panel, or in the song select's search.
        let caret = match self.panel.as_ref().filter(|_| self.settings_open()) {
            Some(panel) => panel.screen.has_caret(),
            None => self.song_select.has_caret(),
        };
        let word = ctrl;
        match scancode {
            // On the song select the letters are mod hotkeys: A, C and X are the search's
            // only while it has a caret; paste always is.
            KEY_A if ctrl && !repeat && (caret || self.settings_open()) => {
                Some(ScreenInput::Edit(EditKey::SelectAll))
            }
            KEY_C if ctrl && !repeat && (caret || self.settings_open()) => Some(ScreenInput::Copy),
            KEY_X if ctrl && !repeat && (caret || self.settings_open()) => Some(ScreenInput::Cut),
            KEY_V if ctrl && !repeat => Some(ScreenInput::Paste),
            // On the song select Home and End walk the list unless the search has the caret.
            KEY_HOME if caret || self.settings_open() => Some(ScreenInput::Edit(EditKey::Move {
                by: Move::Home,
                extend: shift,
            })),
            KEY_END if caret || self.settings_open() => Some(ScreenInput::Edit(EditKey::Move {
                by: Move::End,
                extend: shift,
            })),
            KEY_DELETE if caret => Some(ScreenInput::Edit(EditKey::Delete { word })),
            KEY_LEFT | KEY_RIGHT if ctrl && (caret || self.settings_open()) => {
                Some(ScreenInput::Edit(EditKey::Move {
                    by: match (scancode == KEY_LEFT, word) {
                        (true, _) => Move::WordLeft,
                        (false, _) => Move::WordRight,
                    },
                    extend: shift,
                }))
            }
            _ => None,
        }
    }

    /// The input of the screens, as the song select (the larger set) understands it, and
    /// the key only the results use.
    fn screen_input(&mut self, kind: InputKind) -> Option<ScreenInput> {
        self.track_modifiers(kind);
        // Lazer's key row in focus drops repeats (`KeyBindingRow.OnKeyDown`): a key held
        // past its capture neither walks the rows nor answers the conflict.
        match kind {
            InputKind::KeyRepeat { scancode } if scancode == self.captured_key => return None,
            InputKind::Key {
                scancode,
                down: false,
            } if scancode == self.captured_key => self.captured_key = 0,
            _ => {}
        }
        // A key row that listens takes every key and mouse button, whatever the menus make
        // of them; Escape still goes through, as it cancels.
        let listening = self
            .panel
            .as_ref()
            .filter(|p| p.motion.is_open())
            .and_then(|p| p.screen.listening_row());
        if let Some(row) = listening {
            // A hotkey takes the modifiers held with its key, which alone do not end the
            // capture (ADR-0095).
            let hotkey = Row::ALL
                .get(row)
                .and_then(|r| r.key_slot())
                .is_some_and(KeySlot::is_hotkey);
            match kind {
                InputKind::Key {
                    scancode: KEY_DELETE,
                    down: true,
                } => return Some(ScreenInput::Clear),
                InputKind::Key {
                    scancode,
                    down: true,
                } if hotkey && modifier_bit(scancode).is_some() => return None,
                InputKind::Key {
                    scancode,
                    down: true,
                } if scancode != KEY_ESCAPE => {
                    self.captured_key = scancode;
                    let mods = if hotkey { self.mods() } else { Mods::NONE };
                    return Some(ScreenInput::Capture(keybinds::key_value(Some(Combo {
                        mods,
                        input: Input::Key(scancode),
                    }))));
                }
                InputKind::MouseButton { button, down: true } => {
                    return Some(ScreenInput::Capture(keybinds::key_value(Some(
                        Combo::plain(Input::Mouse(button)),
                    ))));
                }
                _ => {}
            }
        }
        match self.hotkey(kind) {
            Some(KeySlot::ToggleFps) => return Some(ScreenInput::ToggleFps),
            Some(KeySlot::Screenshot) => return Some(ScreenInput::Screenshot),
            Some(KeySlot::ToggleSettings) => return Some(ScreenInput::ToggleSettings),
            Some(slot) if let Some(switch) = skin_switch_of(slot) => {
                return Some(ScreenInput::SkinKey(switch));
            }
            _ => {}
        }
        // The keys of a text box: the settings panel's, or the song select's search.
        if (self.settings_open() || matches!(self.stack.top(), AppScreen::SongSelect))
            && let Some(input) = self.text_key(kind)
        {
            return Some(input);
        }
        // Delete held on a changed row of the settings panel resets it, as holding its reset
        // button does.
        if self.settings_open()
            && let InputKind::Key {
                scancode: KEY_DELETE,
                down,
            } = kind
        {
            return Some(if down {
                ScreenInput::ResetRow
            } else {
                ScreenInput::ResetRowRelease
            });
        }
        // A held Enter confirms a hold button of the settings panel; its release ends it.
        if let InputKind::Key {
            scancode: KEY_ENTER | KEY_KEYPAD_ENTER,
            down: false,
        } = kind
            && self.settings_open()
        {
            return Some(ScreenInput::ActivateRelease);
        }
        // A skin key held past its press does not walk the screens either.
        if let InputKind::KeyRepeat { scancode } = kind
            && self
                .hotkey(InputKind::Key {
                    scancode,
                    down: true,
                })
                .is_some_and(|slot| skin_switch_of(slot).is_some())
        {
            return None;
        }
        // The letters are the mod hotkeys on the song select, and Retry on the results;
        // the open settings panel has them instead.
        let song_select =
            matches!(self.stack.top(), AppScreen::SongSelect) && !self.settings_open();
        let ctrl = self.mods().contains(Mods::CTRL);
        if let InputKind::Key {
            scancode,
            down: true,
        } = kind
            && song_select
            && self.mods().contains(Mods::CTRL)
        {
            match scancode {
                KEY_UP => return Some(ScreenInput::ModSpeed(SPEED_STEP)),
                KEY_DOWN => return Some(ScreenInput::ModSpeed(-SPEED_STEP)),
                KEY_F3 => return Some(ScreenInput::ApproachRate(-APPROACH_RATE_STEP)),
                KEY_F4 => return Some(ScreenInput::ApproachRate(APPROACH_RATE_STEP)),
                // Ctrl+F5 rescans the library; F5 alone is the frame counter's hotkey.
                KEY_F5 => return Some(ScreenInput::Rescan),
                // Ctrl+F gives the open mod panel's search the keys (ADR-0242).
                KEY_F if self.song_select.mods().is_open() => {
                    return Some(ScreenInput::Common(SongSelectInput::Find));
                }
                _ => {}
            }
        }
        // Lazer repeats the last pressed global action on OS key repeats. Here only the
        // steps and the walks repeat: a held Enter, Escape or letter acts once (ADR-0092).
        if let InputKind::KeyRepeat { scancode } = kind {
            if song_select && self.mods().contains(Mods::CTRL) {
                match scancode {
                    KEY_UP => return Some(ScreenInput::ModSpeed(SPEED_STEP)),
                    KEY_DOWN => return Some(ScreenInput::ModSpeed(-SPEED_STEP)),
                    KEY_F3 => return Some(ScreenInput::ApproachRate(-APPROACH_RATE_STEP)),
                    KEY_F4 => return Some(ScreenInput::ApproachRate(APPROACH_RATE_STEP)),
                    _ => {}
                }
            }
            return Some(ScreenInput::Repeat(match scancode {
                // Holding Backspace keeps erasing the search (ADR-0065).
                KEY_BACKSPACE if (song_select || self.settings_open()) && ctrl => {
                    SongSelectInput::EraseWord
                }
                KEY_BACKSPACE if song_select || self.settings_open() => SongSelectInput::Erase,
                KEY_UP => SongSelectInput::Up,
                KEY_DOWN => SongSelectInput::Down,
                KEY_LEFT => SongSelectInput::Left,
                KEY_RIGHT => SongSelectInput::Right,
                KEY_PAGE_UP => SongSelectInput::PageUp,
                KEY_PAGE_DOWN => SongSelectInput::PageDown,
                _ => return None,
            }));
        }
        Some(ScreenInput::Common(match kind {
            InputKind::Key {
                scancode,
                down: true,
            } => match scancode {
                KEY_R if !song_select => return Some(ScreenInput::Retry),
                KEY_F1 => SongSelectInput::ToggleMods,
                KEY_F2 if song_select => SongSelectInput::Random,
                KEY_F3 if song_select => SongSelectInput::Options,
                // With a query typed, Ctrl+Backspace erases a word; without, it deselects
                // the mods like Backspace.
                KEY_BACKSPACE
                    if ctrl
                        && (self.settings_open()
                            || (song_select
                                && (!self.song_select.query().is_empty()
                                    || self.song_select.mods().is_typing()))) =>
                {
                    SongSelectInput::EraseWord
                }
                KEY_BACKSPACE => SongSelectInput::DeselectMods,
                KEY_TAB if song_select => SongSelectInput::ToggleCustomisation,
                KEY_DELETE if song_select => SongSelectInput::ResetSetting,
                KEY_APPLICATION if song_select => SongSelectInput::ScoreMenu,
                KEY_F10 if song_select && self.mods().contains(Mods::SHIFT) => {
                    SongSelectInput::ScoreMenu
                }
                KEY_SPACE if song_select => SongSelectInput::Space,
                // Shift+Tab walks the settings' sections back.
                KEY_TAB if self.settings_open() && self.mods().contains(Mods::SHIFT) => {
                    SongSelectInput::PageUp
                }
                KEY_TAB => return Some(ScreenInput::Tab),
                KEY_UP => SongSelectInput::Up,
                KEY_DOWN => SongSelectInput::Down,
                KEY_LEFT => SongSelectInput::Left,
                KEY_RIGHT => SongSelectInput::Right,
                KEY_PAGE_UP => SongSelectInput::PageUp,
                KEY_PAGE_DOWN => SongSelectInput::PageDown,
                KEY_HOME => SongSelectInput::Home,
                KEY_END => SongSelectInput::End,
                KEY_ENTER | KEY_KEYPAD_ENTER => SongSelectInput::Activate,
                KEY_ESCAPE => SongSelectInput::Back,
                code if matches!(self.stack.top(), AppScreen::Menu(_))
                    && !self.settings_open()
                    && !ctrl
                    && !self.mods().contains(Mods::ALT) =>
                {
                    use slam_ui::menu::MenuItem;
                    // lazer's ButtonSystem keys.
                    let item = match code {
                        19 => MenuItem::Play,
                        18 => MenuItem::Settings,
                        22 => MenuItem::Skins,
                        20 => MenuItem::Exit,
                        _ => return None,
                    };
                    return Some(ScreenInput::MenuHotkey(item));
                }
                code => {
                    let hotkey = match self.live_settings().song_select.mod_hotkeys {
                        ModHotkeyStyle::Sequential => mod_hotkey(code),
                        ModHotkeyStyle::Classic => self.classic_mod_hotkey(code),
                    };
                    return hotkey.filter(|_| song_select).map(ScreenInput::Common);
                }
            },
            InputKind::MouseButton {
                button: MouseButton::X1,
                down: true,
            } => SongSelectInput::Back,
            InputKind::MouseButton {
                button: MouseButton::Right,
                down: true,
            } => SongSelectInput::SecondaryPress {
                x: self.cursor[0],
                y: self.cursor[1],
            },
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: false,
            } => return Some(ScreenInput::Release),
            InputKind::MouseButton {
                button: MouseButton::Left,
                down: true,
            } => SongSelectInput::PointerPress {
                x: self.cursor[0],
                y: self.cursor[1],
            },
            InputKind::MouseMove { x, y } => {
                self.cursor = [x * self.pixels_per_point, y * self.pixels_per_point];
                SongSelectInput::PointerMove {
                    x: self.cursor[0],
                    y: self.cursor[1],
                }
            }
            // The wheel's positive notches go away from the user, towards the list's start.
            InputKind::MouseWheel { y, .. } => SongSelectInput::Scroll { lines: -y },
            _ => return None,
        }))
    }

    /// A shell that knows where the pointer is on the desktop (the window's pointer handle),
    /// for the pen dot of the tablet page.
    pub fn with_pointer(mut self, pointer: slam_input::PointerWatch) -> ShellState {
        self.menu_focus_losses = pointer.keyboard_focus_losses();
        self.pointer = Some(pointer);
        self
    }

    /// Whether the tablet daemon has answered (or failed to) since the panel opened: for
    /// tests that measure only after the answer was taken.
    #[doc(hidden)]
    pub fn tablet_daemon_answered(&self) -> bool {
        self.otd.has_answer()
    }

    /// Stops the tablet page from asking a daemon: for the screenshots.
    #[doc(hidden)]
    pub fn disable_tablet_daemon(&mut self) {
        self.otd.disable_daemon();
    }

    /// Puts the tablet page in a state of the screenshots' fake daemon, and the filter
    /// `expand` open. Does nothing without an open panel.
    #[doc(hidden)]
    pub fn demo_tablet(&mut self, step: TabletDemo, expand: Option<u8>) {
        self.otd.demo(step);
        let summary = self.otd.summary();
        self.otd
            .set_extra_name(Row::ConfigureTablet as usize, &summary);
        if let Some(panel) = &mut self.panel {
            self.otd.refresh(&mut panel.screen);
            if let Some(f) = expand {
                panel
                    .screen
                    .set_filter_expanded(otd::OtdRow::Filter(f).index(), true);
            }
        }
    }

    /// Gives the tablet page the language and the fonts its texts are built and measured
    /// with, and the tablet name for the input section's button.
    fn otd_text_sources(&mut self) {
        let Some(localizer) = &self.localizer else {
            return;
        };
        let measure = self.fonts.as_ref().map(|fonts| {
            let (fonts, layout) = (Arc::clone(fonts), self.settings_layout);
            Box::new(move |text: &str, icon: bool| {
                slam_ui::settings_screen::measure_chip(Arc::clone(&fonts), &layout, text, icon)
            }) as otd::ChipMeasure
        });
        self.otd.set_text_sources(Arc::clone(localizer), measure);
        let summary = self.otd.summary();
        self.otd
            .set_extra_name(Row::ConfigureTablet as usize, &summary);
    }

    /// Takes the newest display lists, if any, and shows them on the open settings panel.
    /// The old lists go back to the `slam-displays` thread.
    fn receive_displays(&mut self) {
        let Some(link) = &mut self.displays else {
            return;
        };
        let Some(mut lists) = link.take() else {
            return;
        };
        self.rows.swap_displays(&mut lists);
        let infos = lists
            .names
            .iter()
            .zip(&lists.displays)
            .map(|(name, d)| otd::screens::DisplayInfo {
                name: name.clone(),
                bounds: d.bounds,
            })
            .collect();
        link.give_back(lists);
        self.measure_pin_menu();
        self.otd.set_displays(infos);
        if self.panel.is_some() {
            // New names may wrap differently.
            self.measure_hints();
        }
        if let Some(panel) = &mut self.panel {
            self.rows.refresh(
                &mut panel.screen,
                self.editing.as_ref().unwrap_or(&self.settings),
            );
            self.otd.refresh(&mut panel.screen);
        }
    }

    /// Sends the start-up check, takes the updater's news, shows it on the open settings
    /// panel and in a toast (ADR-0185). Does not allocate when nothing changed.
    fn receive_updates(&mut self, now_ns: u64) {
        let settings = self.settings.updates;
        self.updates.start(settings.check, settings.channel);
        let polled = self.updates.poll();
        if let Some(variant) = polled.toast {
            self.show_notice(variant, now_ns);
        }
        if polled.installed {
            crate::update::request_restart();
            self.quit_request = true;
        }
        if polled.changed {
            self.notifications.invalidate();
            self.refresh_updates();
        }
    }

    /// Shows the updater's state on the settings panel's rows.
    fn refresh_updates(&mut self) {
        let (Some(panel), Some(localizer)) = (&mut self.panel, &self.localizer) else {
            return;
        };
        if let Some(row) = Row::ALL.iter().position(|r| *r == Row::UpdatesStatus) {
            self.otd
                .set_extra_name(row, &self.updates.status_text(localizer));
        }
        self.otd.refresh(&mut panel.screen);
        self.updates.refresh(&mut panel.screen);
    }

    /// Shows the output latency of the buffer size on the open panel's line under it
    /// (ADR-0210). Allocates: call it when the buffer size, the output's rate or the panel
    /// changes.
    fn refresh_latency(&mut self) {
        let (Some(panel), Some(localizer)) = (&mut self.panel, &self.localizer) else {
            return;
        };
        let settings = self.editing.as_ref().unwrap_or(&self.settings);
        let text = rows::latency_text(localizer, settings.audio.buffer_frames, self.audio_rate);
        self.otd.set_extra_name(Row::BufferLatency as usize, &text);
        self.otd.refresh(&mut panel.screen);
    }

    /// Tells the settings which device the output plays to (ADR-0231): the offset row edits
    /// its entry. Does nothing while it is the same device; allocates only when it changes.
    pub fn set_output_device(&mut self, device: &rows::OutputDevice) {
        if self.rows.output_device() == device {
            return;
        }
        self.rows.set_output_device(device.clone());
        if let Some(panel) = &mut self.panel {
            let settings = self.editing.as_ref().unwrap_or(&self.settings);
            self.rows.refresh(&mut panel.screen, settings);
        }
        self.refresh_offset_device();
    }

    /// Shows the device the offset row edits on the open panel's line under it (ADR-0231).
    /// Allocates: call it when the device or the panel changes.
    fn refresh_offset_device(&mut self) {
        let (Some(panel), Some(localizer)) = (&mut self.panel, &self.localizer) else {
            return;
        };
        let text = self.rows.offset_device_text(localizer);
        self.otd.set_extra_name(Row::OffsetDevice as usize, &text);
        self.otd.refresh(&mut panel.screen);
    }

    /// Tells the settings which rate the output runs at (0: not open), for the latency line.
    pub fn set_audio_rate(&mut self, rate: u32) {
        if self.audio_rate != rate {
            self.audio_rate = rate;
            self.refresh_latency();
        }
    }

    /// Shows the key bindings page's texts on the open panel: the conflicts, the key names
    /// the page's search looks in and the nav button's summary. Allocates: call it when a
    /// binding changes or the panel opens.
    fn refresh_key_page(&mut self) {
        let (Some(panel), Some(editing), Some(localizer)) =
            (&mut self.panel, &self.editing, &self.localizer)
        else {
            return;
        };
        let texts = keybinds::page_texts(editing, localizer);
        if let Some(row) = Row::ALL.iter().position(|r| *r == Row::KeyBindings) {
            self.otd.set_extra_name(row, &texts.summary);
        }
        self.otd.refresh(&mut panel.screen);
        panel.screen.set_key_conflicts(texts.conflicts);
        panel.screen.set_key_texts(texts.keys);
    }

    /// A press on an updater row (ADR-0185).
    fn press_updates(&mut self, row: Row) {
        match row {
            Row::UpdatesStatus => self.updates.check(self.live_settings().updates.channel),
            Row::UpdatesInstall => self.updates.download(),
            Row::UpdatesRestart => self.updates.install(),
            _ => {}
        }
    }

    /// Takes the OpenTabletDriver worker's news and shows it on the open settings panel
    /// (ADR-0166).
    fn receive_otd(&mut self, now_ns: u64) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        if panel.screen.page_section() == Some(otd::SECTION) && self.otd.is_live() {
            let cursor = self
                .pointer
                .as_ref()
                .and_then(|p| otd::desktop_cursor(p.position(), p.origin()));
            self.otd.update_pen(cursor, &mut panel.screen);
        }
        if self.otd.poll(now_ns) {
            let summary = self.otd.summary();
            self.otd
                .set_extra_name(Row::ConfigureTablet as usize, &summary);
            self.otd.refresh(&mut panel.screen);
        }
    }

    /// Hands the files dropped since the last tick to the import thread (none during a play)
    /// and shows the outcome of the imports that finished; a new beatmap or skin makes the
    /// library list its folders again (ADR-0169).
    fn receive_imports(&mut self, now_ns: u64) {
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
            if matches!(report.result, Ok(crate::import::Kind::Skin))
                && let Some(name) = report.skin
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
    }

    /// Writes the filter row's choices into the settings and saves them.
    fn save_filters(&mut self) {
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

    /// Takes the newest list the library thread published, if any.
    fn receive_songs(&mut self) {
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
    fn type_text(&mut self, text: &str, now_ns: u64) {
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
    fn pick_folder(&mut self) {
        if let Some(songs) = &mut self.songs {
            songs.pick_folder();
        }
    }

    /// Gives `events` to the top screen and applies what it asks for at `now_ns`. Stops at
    /// the first exit.
    /// Gives `input` to the open settings panel: its screen, laid out where the panel is
    /// now, or, outside the panel, a press and release that close it (ADR-0095).
    fn panel_input(&mut self, input: ScreenInput, now_ns: u64) {
        if input == ScreenInput::Paste {
            // The window's thread reads the clipboard; the text comes back to `tick`.
            self.paste_target = PasteTarget::Settings;
            self.clipboard.request_paste();
            return;
        }
        let Some(panel) = &mut self.panel else {
            return;
        };
        panel
            .screen
            .set_shift(mods_of(self.modifiers).contains(Mods::SHIFT));
        let width = self.settings_layout.width();
        let shift = panel.motion.shift(now_ns, width);
        let outside = |x: f32| x >= width + shift;
        match input {
            ScreenInput::Common(SongSelectInput::PointerPress { x, .. }) => {
                panel.pressed_outside = outside(x);
                if panel.pressed_outside {
                    return;
                }
            }
            ScreenInput::Release if panel.pressed_outside => {
                panel.pressed_outside = false;
                if outside(self.cursor[0]) {
                    self.close_settings(now_ns);
                }
                return;
            }
            // Each language choice rebuilds the interface; a held arrow must not keep
            // queuing builds while a previous choice is settling (ADR-0223).
            ScreenInput::Repeat(SongSelectInput::Left | SongSelectInput::Right)
                if Row::ALL.get(panel.screen.focus()) == Some(&Row::Language) =>
            {
                return;
            }
            _ => {}
        }
        let layout = self.settings_layout.shifted(shift);
        // Shift with an arrow steps a rate slider by one hertz.
        let fine = self.modifiers & 12 != 0;
        let action = settings_input(input)
            .map(|input| match input {
                SettingsInput::Left if fine => SettingsInput::FineLeft,
                SettingsInput::Right if fine => SettingsInput::FineRight,
                SettingsInput::Scroll { lines } if fine => SettingsInput::FineScroll { lines },
                other => other,
            })
            .and_then(|input| panel.screen.input(input, &layout));
        self.sync_text_fields();
        self.settings_action(action, now_ns);
    }

    /// After the panel's text fields changed: measures them, and hands what a copy or cut
    /// selected to the clipboard.
    fn sync_text_fields(&mut self) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        if let Some(measure) = &mut self.edit_measure {
            measure.sync(&mut panel.screen, &self.settings_layout);
        }
        if let Some(clip) = panel.screen.take_clip() {
            self.clipboard.copy(clip.as_str());
        }
    }

    /// Does what the settings screen asked for: an edit, a press, the close.
    fn settings_action(&mut self, action: Option<SettingsAction>, now_ns: u64) {
        if self.sounds_action(action.as_ref()) {
            return;
        }
        let Some(panel) = &mut self.panel else {
            return;
        };
        let screen = &mut panel.screen;
        match action {
            Some(action @ (SettingsAction::Changed { .. } | SettingsAction::Reset { .. })) => {
                use crate::menu_sounds::MenuSound;
                // A reset puts the row's default in; then it is a change like any other.
                let (row, value, reset) = match action {
                    SettingsAction::Changed { row, value } => (row, Some(value), false),
                    SettingsAction::Reset { row } => (row, self.rows.default_value(row), true),
                    _ => return,
                };
                let Some(value) = value else {
                    return;
                };
                if otd::OtdRow::at(row).is_some() && reset {
                    return;
                }
                if reset {
                    self.ui_sounds.push(MenuSound::HoldDone);
                } else {
                    let at = screen.slider_fraction(row).unwrap_or(0.5);
                    self.ui_sounds.push_at(sound_watch::of_value(value), at);
                }
                if let Some(row) = otd::OtdRow::at(row) {
                    self.otd.apply(row, value);
                    self.otd.refresh(screen);
                } else if let Some(editing) = &mut self.editing {
                    let value = if reset {
                        self.rows.apply_reset(editing, row, value)
                    } else {
                        self.rows.apply(editing, row, value);
                        value
                    };
                    if reset {
                        screen.set_value(row, value);
                    }
                    self.rows.refresh(screen, editing);
                    if row == rows::skin_row() {
                        let skin = editing.skin.name.clone();
                        self.list_presets_for(skin);
                        self.offer_lazer_layout();
                    }
                    if Row::ALL.get(row) == Some(&Row::BufferFrames) {
                        self.refresh_latency();
                    }
                    if Row::ALL.get(row) == Some(&Row::OffsetPerDevice) {
                        self.refresh_offset_device();
                    }
                }
            }
            Some(SettingsAction::Slot { row, slot }) if otd::OtdRow::at(row).is_some() => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                if let Some(row) = otd::OtdRow::at(row) {
                    self.otd.press_slot(row, slot);
                }
                self.otd.refresh(screen);
            }
            Some(SettingsAction::Area {
                row, size, centre, ..
            }) if otd::OtdRow::at(row) == Some(otd::OtdRow::Area) => {
                self.otd.set_tablet_area(size, centre);
                self.otd.refresh(screen);
            }
            Some(SettingsAction::Number { row, field, value })
                if otd::OtdRow::at(row).is_some() =>
            {
                if let Some(row) = otd::OtdRow::at(row) {
                    self.otd.set_number(row, usize::from(field), value);
                }
                self.otd.refresh(screen);
            }
            Some(SettingsAction::Pressed { row }) if otd::OtdRow::at(row).is_some() => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                if let Some(row) = otd::OtdRow::at(row)
                    && self.otd.press(row) == otd::Pressed::Download
                {
                    self.feedback_request = Some(crate::feedback::Kind::OpenTabletDriver);
                }
                self.otd.refresh(screen);
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row).is_some_and(|row| row.is_updater_button()) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.press_updates(Row::ALL[row]);
                self.refresh_updates();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::OpenDataFolder) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.open_data_folder();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::OpenLogFile) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.open_log_file();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::ToolbarResetLayout) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.reset_toolbar_layout();
            }
            Some(SettingsAction::Pressed { row }) if Row::ALL.get(row) == Some(&Row::ResetAll) => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::HoldDone);
                self.reset_all_settings();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::SongsFolder) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.pick_folder();
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::SkinBuilder) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.builder_request = true;
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row) == Some(&Row::HudLayouts) =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.layouts_request = true;
            }
            Some(SettingsAction::Pressed { row })
                if Row::ALL.get(row).and_then(|row| row.feedback()).is_some() =>
            {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                self.feedback_request = Row::ALL.get(row).and_then(|row| row.feedback());
            }
            Some(
                action @ (SettingsAction::KeyCaptured { .. }
                | SettingsAction::KeyCleared { .. }
                | SettingsAction::Pressed { .. }
                | SettingsAction::ConflictResolved { .. }),
            ) => {
                self.ui_sounds.push(crate::menu_sounds::MenuSound::Click);
                if let Some(editing) = &mut self.editing {
                    keybinds::apply(screen, editing, action);
                }
                self.refresh_key_page();
            }
            Some(SettingsAction::Skin { action, .. }) => {
                self.ui_sounds.push(match action {
                    slam_ui::settings_screen::SkinAction::Delete => {
                        crate::menu_sounds::MenuSound::HoldDone
                    }
                    _ => crate::menu_sounds::MenuSound::Click,
                });
                self.skin_action(action, now_ns);
            }
            Some(SettingsAction::RenameSubmit { .. }) => self.skin_rename_submit(now_ns),
            Some(SettingsAction::Close) => self.close_settings(now_ns),
            // The tablet page's actions are wired with the page (ADR-0213).
            Some(
                SettingsAction::Slot { .. }
                | SettingsAction::Area { .. }
                | SettingsAction::Number { .. }
                | SettingsAction::Expanded { .. },
            )
            | None => {}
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
            if let InputKind::Text(text) = event.kind {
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

    /// One tick: ends a finished transition, handles `events`, rewrites every layer of
    /// `snapshot`. Allocates only when `events` navigate.
    pub fn tick(
        &mut self,
        now_ns: u64,
        events: &[InputEvent],
        snapshot: &mut ShellSnapshot,
    ) -> Navigated {
        self.stack.tick(now_ns);
        self.follow_skins();
        self.start_intro(now_ns);
        self.receive_songs();
        self.receive_imports(now_ns);
        self.tick_skin_manage(now_ns);
        self.receive_screenshots(now_ns);
        self.receive_displays();
        self.receive_otd(now_ns);
        self.receive_updates(now_ns);
        let navigated = self.handle(events, now_ns);
        if std::mem::take(&mut self.builder_request) {
            self.open_skin_builder(now_ns);
            self.back_to_settings = matches!(self.stack.top(), AppScreen::SkinBuilder(_));
        }
        if std::mem::take(&mut self.layouts_request) {
            self.open_hud_layouts(now_ns);
            self.back_to_settings = matches!(self.stack.top(), AppScreen::HudLayouts(_));
        }
        self.builder_seq = self.tick_skin_builder(now_ns);
        self.tick_hud_layouts(now_ns);
        self.tick_hud_editor(now_ns);
        self.tick_file_assoc(now_ns);
        self.tick_sounds_page(now_ns);
        self.tick_volume(now_ns, snapshot);
        self.tick_notifications(now_ns, snapshot);
        self.tick_toolbar(now_ns, snapshot);
        self.tick_loader(now_ns);
        if matches!(self.stack.top(), AppScreen::Loader(_)) {
            snapshot.loader_card.clone_from(&self.loader_card);
        }
        self.note_ui_sounds(events, now_ns);
        if self.intro.is_some_and(|intro| intro.is_done(now_ns)) {
            self.intro = None;
        }
        snapshot.intro = self.intro.and_then(|intro| intro.snapshot(now_ns));
        self.refit_song_filters();
        self.refit_mod_panel();
        self.sync_skin_in_use();
        // Delete in a preset's menu, held to the end, removes it (ADR-0242).
        let hold_ms = self.live_settings().gameplay.hold_to_confirm_ms;
        let mods = self.song_select.mods_mut();
        mods.set_hold_ms(hold_ms);
        if let Some(slam_ui::song_select::ModSelectAction::RemovePreset(index)) = mods.tick(now_ns)
        {
            self.ui_sounds.push(crate::menu_sounds::MenuSound::HoldDone);
            self.remove_preset(index);
        }
        self.song_select.tick(now_ns, &self.song_layout);
        self.sync_song_search();
        // The star thread calculates what is in view first (ADR-0134).
        if let (Some(songs), Some((key, span))) = (&self.songs, self.song_select.view_focus()) {
            songs.set_focus(key, span);
        }
        // The ratings shown are with the selected mods (ADR-0151).
        if let Some(songs) = &self.songs {
            songs.set_rating_mods(&slam_osu::stars::RatingMods::of(&self.selected_mods));
        }
        // Not while a play is loading or running: stars wait for the way out (ADR-0135).
        if let Some(songs) = &self.songs {
            songs.set_playing(self.loading || self.playing() || self.gameplay_visible(now_ns));
        }
        if self.setting_rows_for != Some(self.rows_key()) {
            self.rebuild_setting_rows();
        }
        snapshot.display_generation = self.rows.display_generation();
        snapshot.display_selection = self
            .rows
            .display_choice(Row::Display, self.live_settings())
            .1;
        snapshot.leaderboard = self.settings.hud.leaderboard;
        snapshot.preview_music = self.preview_music(now_ns);
        snapshot.fps = FpsDisplay::of(&self.editing.as_ref().unwrap_or(&self.settings).frame);
        snapshot.background_dim = self
            .editing
            .as_ref()
            .unwrap_or(&self.settings)
            .song_select
            .background_dim as f32;
        let details = self.beatmap_details(now_ns);
        self.song_select.set_details(details);
        // The selection glows with the beat of its own music only (ADR-0167).
        let beat = self
            .beat_timing
            .filter(|_| self.menu_track.is_some() && self.menu_track == self.song_select.selected())
            .zip(self.menu_track_ms)
            .map(|(timing, ms)| timing.pulse_at(ms));
        self.song_select.set_beat(beat);
        // The player glows with the beat of what plays: the timing read is the menu
        // music's on the main menu and when it plays the selection.
        let on_menu_now = matches!(self.stack.top(), AppScreen::Menu(_));
        let playing_beat = self
            .beat_timing
            .filter(|_| {
                self.menu_track.is_some()
                    && (on_menu_now || self.menu_track == self.song_select.selected())
            })
            .zip(self.menu_track_ms)
            .map(|(timing, ms)| timing.pulse_at(ms));
        let playing_stars = self.menu_track.and_then(|(set, difficulty)| {
            self.song_select
                .list()
                .sets
                .get(set)?
                .difficulties
                .get(difficulty)?
                .stars
        });
        self.set_now_playing_beat(playing_beat, playing_stars);
        // The logos beat with the menu music (ADR-0186): the main menu's to whatever plays,
        // the song select's corner one to its selection's preview.
        let effects = self.theme.effects;
        let spectrum = self.menu_spectrum_known.then_some(&self.menu_spectrum[..]);
        let timing = self.beat_timing;
        let menu_style = self.live_settings().general.menu_style.ui();
        let menu_links = self.live_settings().general.menu_links;
        if let AppScreen::Menu(menu) = self.stack.top_mut() {
            menu.set_style(menu_style);
            menu.set_links(menu_links);
            menu.set_motion(&self.theme);
            menu.set_hold_ns(Theme::ns(self.theme.hold_confirm_ms));
            let audio = slam_ui::menu::LogoAudio {
                track_ms: self.menu_track_ms,
                timing: timing.as_ref().filter(|_| self.menu_track.is_some()),
                spectrum,
            };
            menu.tick(now_ns, &audio, effects);
        }
        let own = self.menu_track.is_some() && self.menu_track == self.song_select.selected();
        let audio = slam_ui::menu::LogoAudio {
            track_ms: self.menu_track_ms,
            timing: timing.as_ref().filter(|_| own),
            spectrum,
        };
        self.song_select.set_logo_motion(&self.theme);
        self.song_select.tick_logo(now_ns, &audio, effects);
        // The main menu shows the menu music's beatmap or the skin's background
        // (ADR-0119); the other screens the song select's selection.
        let live_general = &self.editing.as_ref().unwrap_or(&self.settings).general;
        let menu_background = live_general.menu_background;
        // Transitions started from now on; one running keeps its length (ADR-0210).
        self.stack.set_animations(
            self.theme.animations,
            self.theme.transition_ns(slam_ui::screen::TRANSITION_NS),
        );
        let on_menu = matches!(self.stack.top(), AppScreen::Menu(_));
        snapshot.menu_background = menu_background != MenuBackground::None;
        snapshot.parallax = if live_general.parallax_enabled {
            live_general.parallax as f32
        } else {
            0.0
        };
        if on_menu {
            snapshot.background_dim = self.theme.menu_background_dim;
        }
        // Between the menu and the song select the one background clears from the menu's
        // dim to the song select's (ADR-0236).
        if let Some(p) = menu_song_progress(self.stack.layers(now_ns).iter().flatten().map(
            |(screen, pose)| {
                (
                    matches!(screen, AppScreen::Menu(_)),
                    matches!(screen, AppScreen::SongSelect),
                    pose.stage,
                )
            },
        )) {
            let menu = self.theme.menu_background_dim;
            let song = self.live_settings().song_select.background_dim as f32;
            snapshot.background_dim = menu + (song - menu) * slam_ui::anim::ease_out_cubic(p);
        }
        let skin = match menu_background {
            MenuBackground::Skin if on_menu => Some(self.menu_skin().cloned()),
            _ => None,
        };
        if let Some(backgrounds) = &mut self.backgrounds {
            // The screens that keep the menu's music show its beatmap too.
            let follows_music = self.menu_track.is_some()
                && matches!(
                    self.stack.top(),
                    AppScreen::SkinBuilder(_) | AppScreen::HudLayouts(_) | AppScreen::HudEditor(_)
                );
            let selected = match follows_music {
                true => self.menu_track,
                false => self.song_select.selected(),
            };
            let source = background_source(
                on_menu,
                menu_background,
                &self.files,
                self.menu_track,
                selected,
                skin.as_ref().and_then(Option::as_ref),
            );
            backgrounds.set_hurried(self.intro.is_some_and(|intro| !intro.is_started()));
            snapshot.background = backgrounds.tick_source(now_ns, source);
        }
        self.tick_thumbnails(&mut snapshot.thumbnails);
        // The cursor's style as edited in the settings screen counts at once (ADR-0124).
        let cursor_style = self
            .editing
            .as_ref()
            .unwrap_or(&self.settings)
            .general
            .menu_cursor;
        let cursor_skin = (cursor_style == CursorStyle::Skin).then(|| self.menu_skin().cloned());
        snapshot.menu_cursor.style = cursor_style;
        snapshot.menu_cursor.size = self
            .editing
            .as_ref()
            .unwrap_or(&self.settings)
            .general
            .menu_cursor_size
            .clamp(0.5, 2.0) as f32;
        snapshot.menu_cursor.skin = match &mut self.skin_cursor {
            Some(link) => {
                let skin = link.tick(cursor_skin.as_ref().map(Option::as_ref));
                snapshot.menu_cursor.seq = link.seq();
                skin
            }
            None => Default::default(),
        };
        // Held only around a play and its results: loaded while the play runs, so the
        // results come up in the skin's look at once.
        let ranking_skin = self
            .stack
            .layers(now_ns)
            .iter()
            .flatten()
            .any(|(screen, _)| matches!(screen, AppScreen::Play(_) | AppScreen::Results(_)))
            .then(|| self.menu_skin().cloned());
        snapshot.ranking = match &mut self.ranking_link {
            Some(link) => {
                let skin = link.tick(ranking_skin.as_ref().map(Option::as_ref));
                snapshot.ranking_seq = link.seq();
                skin
            }
            None => Default::default(),
        };
        // The skin preview strip's images, while the settings panel is open (ADR-0210),
        // and the circle of the window of a skin change while it shows.
        let shows_skin = self.panel.is_some() || self.skin_osd.visible(now_ns, &self.theme);
        let preview_wish = shows_skin.then(|| self.skin_preview_wish());
        snapshot.skin_osd = self.skin_osd.frame();
        snapshot.hints = self.hints_frame(now_ns);
        if !shows_skin {
            self.preview_wish = None;
        }
        if let Some(link) = &mut self.preview_link {
            snapshot.skin_preview = link.tick(preview_wish.as_ref());
            snapshot.skin_preview_seq = link.seq();
        }
        snapshot.ranking.style = self.live_settings().general.results_style;
        let ranking_art = snapshot.ranking.stable().then_some(snapshot.ranking.art);
        if ranking_art != self.ranking_art {
            self.ranking_art = ranking_art;
            self.lay_out_results();
        }
        snapshot.results_placement = self.layouts.results_placement;
        // The beatmap's background behind stable's results is grey 0x99, as McOsu's.
        if self.ranking_art.is_some() && matches!(self.stack.top(), AppScreen::Results(_)) {
            snapshot.background_dim = 1.0 - 0x99 as f32 / 255.0;
        }
        // The screens move aside under the open settings panel (ADR-0179).
        let aside = self.panel.as_ref().map_or(0.0, |p| {
            let [w, h] = self.size;
            screen_shift(
                p.motion.openness(now_ns),
                panel_width(w, h, &self.theme),
                w,
                &self.theme,
            )
        });
        let aside = aside
            + snapshot.notifications.as_ref().map_or(0.0, |content| {
                content.screen_offset(&snapshot.notifications_frame, &self.theme, self.size[0])
            });
        snapshot.aside = aside;
        // Keep the landed logo above both screens until the source layer is gone.
        if self.logo_flight.is_some_and(|f| f.is_done(now_ns)) && !self.stack.in_transition(now_ns)
        {
            self.logo_flight = None;
        }
        // The screen before play holds the logo over its card, the loading arc round it,
        // once it has flown there; going to play, it fades with the card (ADR-0246).
        let held = match self.stack.top() {
            AppScreen::Loader(loader) => {
                let frame = loader.frame();
                let layout = loader.layout(self.size[0], self.size[1], &self.theme);
                let (alpha, size) = frame.logo_fade(now_ns, &self.theme);
                Some((
                    layout.logo_place(),
                    alpha,
                    size,
                    (
                        frame.arc(now_ns, &self.theme),
                        frame.arc_turns(now_ns, &self.theme),
                    ),
                ))
            }
            _ => None,
        };
        let flown = self.logo_flight.map(|f| f.place(now_ns));
        let shown = match (flown, held) {
            (Some(place), None) => Some(place),
            (place, Some((at, alpha, size, _))) => {
                let mut place = place.unwrap_or(at);
                place.opacity *= alpha;
                place.size *= size;
                Some(place)
            }
            (None, None) => None,
        };
        snapshot.logo_arc = held.map(|(.., arc)| arc).filter(|(alpha, _)| *alpha > 0.0);
        snapshot.logo_beat = held.map(|_| self.song_select.logo_snapshot());
        // It moves aside with the screens under the settings panel (ADR-0179).
        snapshot.logo_flight = shown.map(|mut place| {
            place.centre[0] += aside * self.size[0];
            place
        });
        let top: *const AppScreen = self.stack.top();
        let storyboard_ms = self.storyboard_ms;
        snapshot.play_exit = 0.0;
        let mut play_exit = 0.0;
        let mut play_exiting = false;
        let layers = self.stack.layers(now_ns);
        // Under the layouts screen the other one only fades: their storyboard is not its own.
        let over = layers.iter().flatten().any(|(screen, _)| {
            matches!(
                screen,
                AppScreen::HudLayouts(_) | AppScreen::HudEditor(_) | AppScreen::SkinBuilder(_)
            )
        });
        // Of the two of them the editor has the storyboard.
        let editor = layers
            .iter()
            .flatten()
            .any(|(screen, _)| matches!(screen, AppScreen::HudEditor(_)));
        for (slot, layer) in snapshot.layers.iter_mut().zip(layers) {
            *slot = layer.and_then(|(screen, mut pose)| {
                pose.offset += aside;
                // A play the player left goes out over the first part of its storyboard
                // (ADR-0249); the screen it uncovers comes in after.
                let exiting = match (screen, pose.stage) {
                    (AppScreen::Play(_), Stage::Leave { t, back: true }) if t < PLAY_SHOWN => {
                        play_exit = t / PLAY_SHOWN;
                        play_exiting = true;
                        true
                    }
                    _ => false,
                };
                let its_own = match screen {
                    AppScreen::HudEditor(_) => true,
                    AppScreen::HudLayouts(_) | AppScreen::SkinBuilder(_) => !editor,
                    _ => !over,
                };
                if !choreographs(screen) || !its_own {
                    // A screen without a storyboard part of its own fades (ADR-0210).
                    pose.opacity *= unchoreographed_fade(pose.stage, storyboard_ms);
                    pose.stage = Stage::Rest;
                }
                let view = match screen {
                    AppScreen::Menu(menu) => ScreenView::Menu(menu.snapshot(&self.layout, now_ns)),
                    AppScreen::SongSelect => ScreenView::SongSelect(self.song_select.snapshot()),
                    AppScreen::Results(results) => ScreenView::Results(results.snapshot()),
                    AppScreen::Loader(loader) => ScreenView::Loader(loader.frame()),
                    AppScreen::SkinBuilder(builder) => ScreenView::SkinBuilder {
                        frame: builder.frame(),
                        images: self.builder_images(),
                        thumbs: std::sync::Arc::clone(&self.builder.images),
                        seq: self.builder_seq,
                    },
                    AppScreen::HudLayouts(screen) => ScreenView::HudLayouts(screen.frame()),
                    AppScreen::HudEditor(screen) => ScreenView::HudEditor {
                        frame: screen.frame(),
                        places: self.editor.places(),
                        at_ms: self.editor.held_ms(),
                    },
                    AppScreen::Play(id) if std::ptr::eq(screen, top) || exiting => {
                        ScreenView::Play(*id)
                    }
                    AppScreen::Play(_) => return None,
                };
                Some(LayerSnapshot { view, pose })
            });
        }
        snapshot.play_exit = play_exit;
        // The play the player left is drawn under the song select coming back, which fades
        // in over its last picture (ADR-0249): no black between them.
        if play_exiting {
            snapshot.layers.swap(0, 1);
        }
        snapshot.play_soft_start = self
            .soft_start
            .filter(|_| matches!(self.stack.top(), AppScreen::Play(_) | AppScreen::Loader(_)));
        if self
            .panel
            .as_ref()
            .is_some_and(|p| p.motion.is_gone(now_ns))
        {
            // Navigation: the screen goes with the panel, the place in its list stays.
            if let Some(panel) = self.panel.take() {
                self.settings_position = panel.screen.main_position();
                self.settings_page_position = panel.screen.page_position();
            }
        }
        let layout = self.settings_layout;
        if let Some(text) = self.clipboard.take_paste() {
            match std::mem::take(&mut self.paste_target) {
                PasteTarget::Settings => {
                    if let Some(panel) = &mut self.panel {
                        panel.screen.paste(&text);
                        self.sync_text_fields();
                    }
                }
                PasteTarget::SongSearch => {
                    if matches!(self.stack.top(), AppScreen::SongSelect) {
                        self.song_select.paste(&text, &self.song_layout);
                    }
                }
                PasteTarget::None => {}
            }
        }
        if let Some(panel) = &mut self.panel {
            // The list scrolls smoothly (ADR-0133).
            let confirmed = panel.screen.tick(now_ns, &layout);
            self.settings_action(confirmed, now_ns);
        }
        snapshot.panel = self.panel.as_ref().map(|p| {
            let mut settings = p.screen.snapshot();
            settings.toolbar_editor =
                Some((ShellState::toolbar_editor_row(), snapshot.toolbar.editor()));
            settings.pin_feedback = self.toolbar_pin_feedback;
            PanelView {
                settings,
                openness: p.motion.openness(now_ns),
            }
        });
        navigated
    }
}

/// The input of a screen: the song select's set, plus the key of the results and the two
/// only the settings use.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ScreenInput {
    Common(SongSelectInput),
    /// An OS repeat of a held key that steps or walks (ADR-0092).
    Repeat(SongSelectInput),
    Retry,
    /// The Tab key.
    Tab,
    /// The primary button released.
    Release,
    /// Enter went up while the settings panel is open (a hold button ends).
    ActivateRelease,
    /// Delete went down or up while the settings panel is open and no key row listens: the
    /// hold that resets the focused changed row.
    ResetRow,
    ResetRowRelease,
    /// Any key or mouse button, while a key row listens.
    Capture(KeyValue),
    /// Delete, while a key row listens.
    Clear,
    /// Ctrl+Up/Down on the song select: the mod speed by this much.
    ModSpeed(f64),
    /// Ctrl+F3/F4 on the song select: the approach rate by this much.
    ApproachRate(f64),
    /// F5 on the song select: list the songs and skins folders again (ADR-0169).
    Rescan,
    /// The FPS counter's hotkey, on any screen (ADR-0060).
    ToggleFps,
    /// The screenshot hotkey, on any screen (ADR-0206).
    Screenshot,
    /// The settings panel's hotkey (ADR-0095).
    ToggleSettings,
    /// A main menu button's key (ADR-0186).
    MenuHotkey(slam_ui::menu::MenuItem),
    /// A skin key, on any screen the scope allows (ADR-0201).
    SkinKey(skin_keys::SkinSwitch),
    /// An editing key of a text field of the settings panel (Ctrl+arrows, Home, End, Delete,
    /// Ctrl+A).
    Edit(slam_ui::widgets::EditKey),
    /// Ctrl+C, Ctrl+X and Ctrl+V in the settings panel.
    Copy,
    Cut,
    Paste,
}

impl ScreenInput {
    fn common(self) -> Option<SongSelectInput> {
        match self {
            ScreenInput::Common(input) | ScreenInput::Repeat(input) => Some(input),
            ScreenInput::Release => Some(SongSelectInput::PointerRelease),
            // The song select's search edits like the settings' (ADR-0237).
            ScreenInput::Edit(key) => Some(SongSelectInput::Edit(key)),
            ScreenInput::Copy => Some(SongSelectInput::Copy),
            ScreenInput::Cut => Some(SongSelectInput::Cut),
            _ => None,
        }
    }
}

/// Puts every setting back to its default but the folders. Of the paths the settings hold
/// only the songs folder is kept.
pub(crate) fn reset_all(settings: &mut Settings) {
    let paths = settings.paths.clone();
    *settings = Settings {
        paths,
        ..Settings::default()
    };
}

/// Makes the edited settings the ones in force, and asks for them to be saved, if they
/// differ. The sliders' values are rounded to their steps first.
fn commit_settings(
    settings: &mut Settings,
    editing: &mut Option<Settings>,
    save_request: &mut Option<Box<Settings>>,
) -> bool {
    let Some(mut edited) = editing.take() else {
        return false;
    };
    // The songs folder is the library's: it may have changed while the screen was open.
    edited.paths.songs.clone_from(&settings.paths.songs);
    round_for_save(&mut edited);
    if edited == *settings {
        return false;
    }
    *settings = edited.clone();
    *save_request = Some(Box::new(edited));
    true
}

/// The input as the settings screen understands it.
fn settings_input(input: ScreenInput) -> Option<SettingsInput> {
    Some(match input {
        ScreenInput::Tab => SettingsInput::NextSection,
        ScreenInput::Release => SettingsInput::PointerRelease,
        ScreenInput::ActivateRelease => SettingsInput::ActivateRelease,
        ScreenInput::ResetRow => SettingsInput::ResetRow,
        ScreenInput::ResetRowRelease => SettingsInput::ResetRowRelease,
        ScreenInput::Capture(key) => SettingsInput::Captured(key),
        ScreenInput::Clear => SettingsInput::Clear,
        ScreenInput::Edit(key) => SettingsInput::Edit(key),
        ScreenInput::Copy => SettingsInput::Copy,
        ScreenInput::Cut => SettingsInput::Cut,
        ScreenInput::Paste => return None,
        ScreenInput::Retry
        | ScreenInput::ModSpeed(_)
        | ScreenInput::ApproachRate(_)
        | ScreenInput::Rescan
        | ScreenInput::ToggleFps
        | ScreenInput::Screenshot
        | ScreenInput::ToggleSettings
        | ScreenInput::SkinKey(_)
        | ScreenInput::MenuHotkey(_) => {
            return None;
        }
        ScreenInput::Common(input) => match input {
            SongSelectInput::Up => SettingsInput::Up,
            SongSelectInput::Down => SettingsInput::Down,
            SongSelectInput::Left => SettingsInput::Left,
            SongSelectInput::Right => SettingsInput::Right,
            SongSelectInput::PageUp => SettingsInput::PrevSection,
            SongSelectInput::PageDown => SettingsInput::NextSection,
            SongSelectInput::Activate => SettingsInput::Activate,
            SongSelectInput::Back => SettingsInput::Back,
            SongSelectInput::PointerMove { x, y } => SettingsInput::PointerMove { x, y },
            SongSelectInput::PointerPress { x, y } => SettingsInput::PointerPress { x, y },
            SongSelectInput::Scroll { lines } => SettingsInput::Scroll { lines },
            // Backspace, as the song select's search takes it.
            SongSelectInput::DeselectMods => SettingsInput::Erase,
            SongSelectInput::EraseWord => SettingsInput::EraseWord,
            _ => return None,
        },
        ScreenInput::Repeat(input) => match input {
            SongSelectInput::Up => SettingsInput::Up,
            SongSelectInput::Down => SettingsInput::Down,
            SongSelectInput::Left => SettingsInput::Left,
            SongSelectInput::Right => SettingsInput::Right,
            SongSelectInput::PageUp => SettingsInput::PrevSection,
            SongSelectInput::PageDown => SettingsInput::NextSection,
            SongSelectInput::Erase => SettingsInput::Erase,
            SongSelectInput::EraseWord => SettingsInput::EraseWord,
            _ => return None,
        },
    })
}

/// Whether the play screen goes: the player quit, or the results show (a second after
/// passing, as lazer's `progressToResults`).
/// The settings panel over the screens (ADR-0095).
struct Panel {
    screen: Box<SettingsScreen>,
    motion: PanelMotion,
    /// The primary button went down outside the panel: its release outside closes it, as
    /// lazer's `OsuFocusedOverlayContainer`.
    pressed_outside: bool,
}

/// The bit of [`ShellState::modifiers`] for a modifier key's scancode.
fn modifier_bit(scancode: u16) -> Option<u8> {
    Some(match scancode {
        KEY_LEFT_CTRL => 1,
        KEY_RIGHT_CTRL => 2,
        KEY_LEFT_SHIFT => 4,
        KEY_RIGHT_SHIFT => 8,
        KEY_LEFT_ALT => 16,
        KEY_RIGHT_ALT => 32,
        _ => return None,
    })
}

/// Notes in `modifiers` a modifier key going down or up.
fn track(modifiers: &mut u8, kind: InputKind) {
    if let InputKind::Key { scancode, down } = kind
        && let Some(bit) = modifier_bit(scancode)
    {
        if down {
            *modifiers |= bit;
        } else {
            *modifiers &= !bit;
        }
    }
}

/// The modifiers held in `modifiers`, left and right as one.
fn mods_of(modifiers: u8) -> Mods {
    let mut mods = Mods::NONE;
    for (bits, m) in [(3, Mods::CTRL), (12, Mods::SHIFT), (48, Mods::ALT)] {
        if modifiers & bits != 0 {
            mods = mods.with(m);
        }
    }
    mods
}

/// The skin switch a hotkey slot makes, if it is one of the skin keys.
fn skin_switch_of(slot: KeySlot) -> Option<skin_keys::SkinSwitch> {
    match slot {
        KeySlot::PreviousSkin => Some(skin_keys::SkinSwitch::Previous),
        KeySlot::NextSkin => Some(skin_keys::SkinSwitch::Next),
        KeySlot::RandomSkin => Some(skin_keys::SkinSwitch::Random),
        _ => None,
    }
}

/// The hotkey of `settings` that `kind` presses with `modifiers` held: the modifiers must
/// be exactly the hotkey's (ADR-0095).
fn hotkey_of(settings: &Settings, modifiers: u8, kind: InputKind) -> Option<KeySlot> {
    let input = match kind {
        InputKind::Key {
            scancode,
            down: true,
        } if modifier_bit(scancode).is_none() => Input::Key(scancode),
        InputKind::MouseButton { button, down: true } => Input::Mouse(button),
        _ => return None,
    };
    settings.hotkey(Combo {
        mods: mods_of(modifiers),
        input,
    })
}

fn play_over(state: PlayState) -> bool {
    matches!(state, PlayState::Results | PlayState::Exited)
}

/// Where the player goes when a play ends: the results of a passed play replace it, a
/// failed or quit play is popped back to the song select.
/// How long the texts fade in again after a language switch, ms at speed 1 (ADR-0210).
const TEXT_REFRESH_MS: f32 = 220.0;

/// How far a storyboard between the main menu and the song select is towards the song
/// select, 0 to 1, from the visible layers given as (is the menu, is the song select, its
/// stage); `None` when no such storyboard runs.
fn menu_song_progress(layers: impl Iterator<Item = (bool, bool, Stage)>) -> Option<f32> {
    let mut menu = false;
    let mut song = None;
    for (is_menu, is_song, stage) in layers {
        menu |= is_menu;
        if is_song {
            song = match stage {
                Stage::Enter { t, back: false } => Some(t),
                Stage::Leave { t, back: true } => Some(1.0 - t),
                _ => None,
            };
        }
    }
    song.filter(|_| menu)
}

/// Whether `screen` moves its own parts in a storyboarded transition (ADR-0210); the others
/// only fade.
fn choreographs(screen: &AppScreen) -> bool {
    matches!(
        screen,
        AppScreen::Menu(_)
            | AppScreen::SongSelect
            | AppScreen::Results(_)
            | AppScreen::HudLayouts(_)
            | AppScreen::HudEditor(_)
            | AppScreen::SkinBuilder(_)
    )
}

/// How visible a screen without a storyboard part is at `stage` of a storyboard
/// `storyboard_ms` long: it goes in the first [`UNCHOREOGRAPHED_FADE_MS`] and comes in the
/// last ones, so the storyboarded screen has the middle to itself.
fn unchoreographed_fade(stage: Stage, storyboard_ms: f32) -> f32 {
    use slam_ui::choreography::part;
    let fade = UNCHOREOGRAPHED_FADE_MS.min(storyboard_ms);
    match stage.storyboard_ms(storyboard_ms) {
        None => 1.0,
        Some(ms) if matches!(stage, Stage::Leave { .. }) => 1.0 - part(ms, 0.0, fade),
        Some(ms) => part(ms, storyboard_ms - fade, fade),
    }
}

/// The part of the storyboard out of a play the player left over which its picture stays
/// up and goes to black (ADR-0249).
const PLAY_SHOWN: f32 = 0.55;

/// How long a screen without a storyboard part fades (ADR-0210).
const UNCHOREOGRAPHED_FADE_MS: f32 = 300.0;

/// Which screen a navigation goes to, for choosing its storyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScreenKind {
    Menu,
    SongSelect,
    Loader,
    Play,
    Results,
    HudLayouts,
    HudEditor,
    Other,
}

impl ScreenKind {
    fn of(screen: &AppScreen) -> ScreenKind {
        match screen {
            AppScreen::Menu(_) => ScreenKind::Menu,
            AppScreen::SongSelect => ScreenKind::SongSelect,
            AppScreen::Loader(_) => ScreenKind::Loader,
            AppScreen::Play(_) => ScreenKind::Play,
            AppScreen::Results(_) => ScreenKind::Results,
            AppScreen::HudLayouts(_) => ScreenKind::HudLayouts,
            AppScreen::HudEditor(_) => ScreenKind::HudEditor,
            // It comes in as the layouts screen does.
            AppScreen::SkinBuilder(_) => ScreenKind::HudLayouts,
        }
    }
}

/// The storyboard of going from `from` to `to`, in its own ms at speed 1; `None` for the
/// plain transition (ADR-0210, `docs/design/mockups/storyboard-*.png`).
fn storyboard(from: ScreenKind, to: ScreenKind) -> Option<f32> {
    use ScreenKind::*;
    use slam_ui::choreography::{
        EDITOR_IN_MS, EDITOR_OUT_MS, LAYOUTS_IN_MS, LAYOUTS_OUT_MS, MENU_TO_SONG_SELECT_MS,
        PLAY_AWAY_MS, PLAY_TO_RESULTS_MS, RESULTS_AWAY_MS, SONG_SELECT_TO_MENU_MS,
        SONG_SELECT_TO_PLAY_MS, SONG_SELECT_TO_RESULTS_MS,
    };
    match (from, to) {
        (Menu, SongSelect) => Some(MENU_TO_SONG_SELECT_MS),
        (SongSelect, Menu) => Some(SONG_SELECT_TO_MENU_MS),
        (SongSelect, Loader | Play) => Some(SONG_SELECT_TO_PLAY_MS),
        (Play, Results) => Some(PLAY_TO_RESULTS_MS),
        // A local score opens and closes with the results' own storyboard (ADR-0249).
        (SongSelect, Results) => Some(SONG_SELECT_TO_RESULTS_MS),
        (Results, SongSelect | Loader | Play) => Some(RESULTS_AWAY_MS),
        // The player left the play: it goes to black, the song select comes in after.
        (Play, SongSelect) => Some(PLAY_AWAY_MS),
        // The layouts come over whatever they were opened from (ADR-0252).
        (_, HudEditor) => Some(EDITOR_IN_MS),
        (HudEditor, _) => Some(EDITOR_OUT_MS),
        (_, HudLayouts) => Some(LAYOUTS_IN_MS),
        (HudLayouts, _) => Some(LAYOUTS_OUT_MS),
        _ => None,
    }
}

fn after_play(results: Option<ResultsData>) -> Nav<AppScreen> {
    match results {
        Some(data) => Nav::Replace(AppScreen::Results(Results::new(data))),
        None => Nav::Pop,
    }
}

/// The input as the results understand it.
fn results_input(input: ScreenInput) -> Option<ResultsInput> {
    Some(match input {
        ScreenInput::Tab
        | ScreenInput::ActivateRelease
        | ScreenInput::ResetRow
        | ScreenInput::ResetRowRelease
        | ScreenInput::Capture(_)
        | ScreenInput::Clear
        | ScreenInput::Edit(_)
        | ScreenInput::Copy
        | ScreenInput::Cut
        | ScreenInput::Paste
        | ScreenInput::ModSpeed(_)
        | ScreenInput::ApproachRate(_)
        | ScreenInput::Rescan
        | ScreenInput::ToggleFps
        | ScreenInput::Screenshot
        | ScreenInput::ToggleSettings
        | ScreenInput::SkinKey(_)
        | ScreenInput::MenuHotkey(_) => {
            return None;
        }
        // The stable look scrolls (ADR-0161).
        ScreenInput::Common(scroll) | ScreenInput::Repeat(scroll)
            if matches!(
                scroll,
                SongSelectInput::Up
                    | SongSelectInput::Down
                    | SongSelectInput::PageUp
                    | SongSelectInput::PageDown
                    | SongSelectInput::Home
                    | SongSelectInput::End
                    | SongSelectInput::Scroll { .. }
            ) =>
        {
            match scroll {
                SongSelectInput::Up => ResultsInput::Step { forward: false },
                SongSelectInput::Down => ResultsInput::Step { forward: true },
                SongSelectInput::PageUp => ResultsInput::Page { delta: -1.0 },
                SongSelectInput::PageDown => ResultsInput::Page { delta: 1.0 },
                SongSelectInput::Home => ResultsInput::Edge { bottom: false },
                SongSelectInput::End => ResultsInput::Edge { bottom: true },
                SongSelectInput::Scroll { lines } => ResultsInput::Scroll { delta: lines },
                _ => return None,
            }
        }
        ScreenInput::Retry => ResultsInput::Retry,
        ScreenInput::Common(SongSelectInput::Back) => ResultsInput::Back,
        // The miss browser's preview (ADR-0249).
        ScreenInput::Common(SongSelectInput::Space) => ResultsInput::Toggle,
        ScreenInput::Common(SongSelectInput::Left) | ScreenInput::Repeat(SongSelectInput::Left) => {
            ResultsInput::Nudge { forward: false }
        }
        ScreenInput::Common(SongSelectInput::Right)
        | ScreenInput::Repeat(SongSelectInput::Right) => ResultsInput::Nudge { forward: true },
        // The left button comes up as its own input: it ends a drag of the preview or of
        // the speed slider.
        ScreenInput::Release | ScreenInput::Common(SongSelectInput::PointerRelease) => {
            ResultsInput::PointerRelease
        }
        ScreenInput::Common(SongSelectInput::PointerMove { x, y }) => {
            ResultsInput::PointerMove { x, y }
        }
        ScreenInput::Common(SongSelectInput::PointerPress { x, y }) => {
            ResultsInput::PointerPress { x, y }
        }
        ScreenInput::Common(_) | ScreenInput::Repeat(_) => return None,
    })
}

/// The song select's input as the main menu understands it.
fn menu_input(input: SongSelectInput) -> Option<MenuInput> {
    Some(match input {
        SongSelectInput::Up => MenuInput::Up,
        SongSelectInput::Down => MenuInput::Down,
        SongSelectInput::Activate => MenuInput::Activate,
        SongSelectInput::Back => MenuInput::Back,
        SongSelectInput::PointerMove { x, y } => MenuInput::PointerMove { x, y },
        SongSelectInput::PointerPress { x, y } => MenuInput::PointerPress { x, y },
        _ => return None,
    })
}

/// The window's audio: one output at a time (ADR-0045, ADR-0089).
struct Audio {
    /// The play's track, playing on under the results.
    player: MusicPlayer,
    /// The menus' two decks (ADR-0090).
    previews: [MusicPlayer; 2],
    mixer: MixerHandle,
    output: Arc<AudioPosition>,
    music: Arc<MusicPosition>,
    /// The gains `mixer` and `player` were last given.
    volumes: AppliedVolumes,
    /// Rate of the mixer, the tracks and the output (ADR-0102).
    sample_rate: u32,
    /// The output's counters and buffer, for the FPS counter (ADR-0138).
    counters: Arc<StreamCounters>,
    buffer_frames: u32,
    /// The device the output plays to: the key its offset is saved under (ADR-0231).
    device: rows::OutputDevice,
}

impl Audio {
    /// The output's counters now, for the FPS counter. Relaxed loads only.
    fn reading(&self) -> AudioReading {
        let [a, b] = &self.previews;
        AudioReading::of(
            &self.counters,
            &[self.player.stats(), a.stats(), b.stats()],
            self.buffer_frames,
            self.sample_rate,
        )
    }
}

/// How long a play's track may take to open.
const TRACK_TIMEOUT_NS: u64 = 10_000_000_000;
/// How long the mixer must have had no voice before a quit play's samples may go: longer
/// than any output buffer, so that it has taken every command queued before the stop.
const VOICES_IDLE_NS: u64 = 100_000_000;

/// Where the play the player asked for is.
enum Pending {
    Idle,
    /// The loader prepares the play of this request.
    Preparing(u64),
    /// Play `id` is prepared; its track of `generation` is opening since `since_ns`, or
    /// opened (`opened`) and waiting for the screen before play to go (ADR-0190).
    Track {
        id: u64,
        prepared: Box<Prepared>,
        generation: u32,
        since_ns: u64,
        opened: bool,
    },
}

/// How far the play on the stack is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ending {
    Playing,
    /// The player quit: its looping sounds are stopping.
    Sounds,
}

/// Whether a play of `beatmap` starts in its intro, which counts as a break: its
/// background is lighter then (ADR-0249). Allocates the break periods (a play's start).
fn starts_in_break(beatmap: &slam_osu::Beatmap) -> bool {
    let start = slam_osu::lead_in::earliest_start_time(beatmap, None);
    let gameplay = slam_osu::lead_in::gameplay_start_time(beatmap);
    slam_osu::breaks::BreakTracker::new(&beatmap.breaks, gameplay)
        .update(start, false)
        .is_break_time
}

/// A miss preview on its way to the draw thread (ADR-0249).
struct MissPreview {
    id: u64,
    scene: PlayScene,
    frames: crate::miss_preview::PreviewFrames,
}

/// A play on the stack.
struct Game {
    session: Box<PlaySession>,
    ending: Ending,
    /// The play's id, and what its results show besides the score; made when it starts.
    id: u64,
    title: String,
    /// The mapper, star rating and difficulty, for the results (ADR-0161).
    info: results::PlayInfo,
    mods: ResultsMods,
    /// The beatmap file played: its offset is kept when the play ends.
    map: Option<PathBuf>,
    /// What the replays of the play's passed attempts name its beatmap by.
    beatmap: Arc<ReplayBeatmap>,
    /// What the play was prepared with; `None` when not known.
    options: Option<PlayOptions>,
    /// The display sizes of the play's skin's stable pause buttons, if it has them all
    /// (ADR-0122).
    stable_pause: Option<[[f32; 2]; 3]>,
    /// Autoplay: nothing to practise.
    watched: bool,
}

/// Lays the pause and fail menus of `session` out as `(style, scale, scheme)` say
/// (ADR-0122): stable's style without the skin's buttons is SLAM's.
fn style_menu(
    session: &mut PlaySession,
    (style, scale, scheme): (
        crate::settings::PauseMenuStyle,
        f32,
        slam_ui::theme::ColourScheme,
    ),
    stable_pause: Option<[[f32; 2]; 3]>,
) {
    let sizes = stable_pause.unwrap_or_default();
    session.set_menu_style(menu_style(style, stable_pause.is_some()), scheme, sizes);
    session.set_menu_scale(scale);
}

/// The style the pause and fail menus show for the setting `style` (ADR-0122).
fn menu_style(
    style: crate::settings::PauseMenuStyle,
    stable_pause: bool,
) -> slam_play::menu_overlay::MenuStyle {
    use crate::settings::PauseMenuStyle;
    use slam_play::menu_overlay::MenuStyle;
    match style {
        PauseMenuStyle::Slam => MenuStyle::Slam,
        PauseMenuStyle::Lazer => MenuStyle::Lazer,
        PauseMenuStyle::Stable if stable_pause => MenuStyle::Stable,
        PauseMenuStyle::Stable => MenuStyle::Slam,
    }
}

/// The play prepared again with changed settings, to take its scene and samples (ADR-0096).
enum Reskin {
    Idle,
    /// Asked of the loader as this request, with these options, for the play of this id.
    Preparing(u64, PlayOptions, u64),
    /// Ready for the play of this id, waiting for it to show its pause or fail menu.
    Ready(Box<Prepared>, PlayOptions, u64),
}

/// A quit play whose voices the mixer silences. The session keeps its samples until the
/// mixer has handed all of theirs back, so that the update thread never drops the last
/// reference to one.
struct Retiring {
    session: Box<PlaySession>,
    beatmap: Arc<ReplayBeatmap>,
    /// Since when the mixer has had no voice.
    idle_since: Option<u64>,
}

impl Retiring {
    /// What the loader takes to free the session.
    fn into_trash(self) -> Trash {
        Trash::Session(self.session, self.beatmap)
    }
}

/// How long the last picture of a play is kept for its way out: longer than the storyboard
/// at the slowest animation speed.
const LAST_PLAY_NS: u64 = 2_500_000_000;

/// The update side of plays: loads them, runs the one on top, frees them via the loader.
struct PlayHost {
    audio: Audio,
    /// Feeds the FPS counter's audio figures (ADR-0138).
    audio_feed: AudioFeed,
    /// The `slam-audio-output` thread, which owns the output (ADR-0089); `None` in tests
    /// and when it did not start.
    output: Option<OutputLink<Audio>>,
    /// The output settings last asked of the output thread.
    requested: crate::settings::Audio,
    /// An output is opening: `audio` is silent, and no play starts until it comes.
    switching: bool,
    /// Neither the asked nor the previous output opened: `audio` is silent, and no play
    /// starts until an output opens.
    no_output: bool,
    /// Old handles the output thread has not taken yet, offered again every tick.
    retired: Option<Box<Audio>>,
    /// The track `audio.player` last loaded, to play on in a new output.
    track: Option<PathBuf>,
    /// The music of the menus and the song select (ADR-0090).
    menu_music: MenuMusic,
    /// A playlist was asked to play on the song select, which owns the music: its first
    /// track starts when the main menu is next on top.
    play_on_menu: bool,
    /// The song select's selection and since when, to wait for it to settle.
    selection: (Option<(usize, usize)>, u64),
    /// The beatmap whose music plays in the menus, by set and difficulty (ADR-0119).
    music_at: Option<(usize, usize)>,
    /// The list `music_at` counts in.
    music_files: Arc<SongFiles>,
    /// Where the menu music was last heard, ms: the player keeps showing it for the few
    /// milliseconds a seek leaves the position unknown (ADR-0178).
    player_ms: f64,
    /// The tempo and frequency the preview decks have (ADR-0167); `None` until both
    /// took them, so a failed send is retried.
    preview_speed: Option<(f64, f64)>,
    /// Plays the menus' sounds (ADR-0120).
    ui_sounds: ui_sounds::UiSoundPlayer,
    loader: LoaderLink,
    /// Scenes for the draw thread, one per play, named by the play's id.
    scenes: rtrb::Producer<(u64, PlayScene)>,
    /// The miss browser's previews for the draw thread (ADR-0249).
    previews: rtrb::Producer<MissPreview>,
    /// Blocks the Windows key while playing (ADR-0094).
    win_key: WinKeyBlock,
    /// The play showed its pause or fail menu at its last tick (ADR-0095).
    menu_shown: bool,
    pending: Pending,
    game: Option<Game>,
    /// The last snapshot of the play that ended, and until when it is still shown.
    last_play: Box<PlaySnapshot>,
    last_until_ns: u64,
    /// Apart from `game`: a mixer that stops taking commands (lost device) keeps this
    /// session to the end, not the next play from starting.
    retiring: Option<Retiring>,
    /// The track still has to be given its plain sound after a play.
    track_reset: bool,
    next_request: u64,
    /// The options and rules profile of the play asked of the loader, as request id. The
    /// session takes the profile asked with its request (ADR-0150), so a settings change
    /// meanwhile affects the next play only.
    play_requested: Option<(u64, PlayOptions, RulesProfile)>,
    /// The running play prepared again with changed settings (ADR-0096).
    reskin: Reskin,
    /// The window in points, as gameplay input takes it.
    points: [f32; 2],
    /// Where the play's own area starts, in the points of `points` (ADR-0261).
    play_origin: [f32; 2],
    input: PlayInput,
    /// Formats the texts of a play's results, which hold numbers.
    localizer: Arc<Localizer>,
    /// The startup intro's effects and its speech (ADR-0256); `None` with either off. Kept
    /// for good, so that the audio thread never drops the last reference.
    intro_sounds: [Option<Arc<Sample>>; 2],
    /// The voices playing `intro_sounds`, or [`VoiceId::NONE`].
    intro_voices: [VoiceId; 2],
    /// The menu's first track, picked while the intro still holds the music (ADR-0256).
    first_track: Option<Picked>,
    /// What the voice says at the exit; `None` with it off (ADR-0257). Kept for good.
    goodbye: Option<Arc<Sample>>,
    /// The pause and fail menus' style, scale and colour scheme (ADR-0122).
    pause_menu: (
        crate::settings::PauseMenuStyle,
        f32,
        slam_ui::theme::ColourScheme,
    ),
    /// How long quick retry and quick exit are held, in nanoseconds
    /// (`gameplay.hold_to_confirm_ms`). Applies live.
    hold_ns: u64,
    /// Practice mode may start (`gameplay.practice`, ADR-0262).
    practice: bool,
    /// `gameplay.restart_animation` (ADR-0164).
    restart_animation: bool,
    /// A running play takes a look prepared again at once, not in its menu
    /// (`skin.apply_in_play`, ADR-0202). Applies live.
    reskin_now: bool,
    /// Whether the interface effects are on (ADR-0123).
    effects: bool,
}

/// What a play takes from the settings on the update thread.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PlayInput {
    bindings: Bindings,
    /// Mouse buttons press in gameplay (lazer's `MouseDisableButtons` off).
    mouse_buttons: bool,
    offsets: Offsets,
    /// Block the Windows key while playing (lazer's `GameplayDisableWinKey`, ADR-0094);
    /// applies at once, not from the next play.
    disable_win_key: bool,
}

impl PlayInput {
    fn new(settings: &Settings) -> PlayInput {
        PlayInput {
            bindings: settings.bindings(),
            mouse_buttons: settings.gameplay.mouse_buttons,
            offsets: Offsets {
                global_ms: settings.timing.global_offset_ms,
                // Each play takes its beatmap's ([`ShellState::beatmap_offset`]).
                beatmap_ms: 0.0,
            },
            disable_win_key: settings.gameplay.disable_win_key,
        }
    }
}

/// Whether the Windows key is blocked in `state`: while lazer's player is
/// `LocalUserPlayingState.Playing`, so not paused, resuming, in a break, failed or passed.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/Player.cs (updateGameplayState)
fn blocks_win_key(state: PlayState, is_break_time: bool) -> bool {
    matches!(state, PlayState::Waiting | PlayState::Playing) && !is_break_time
}

impl PlayHost {
    /// The title and mods of the running play, for the Discord status.
    fn discord_play(&self) -> Option<crate::discord::Play> {
        let game = self.game.as_ref()?;
        let mods = game.mods.iter().map(|m| m.as_str()).collect::<Vec<_>>();
        Some(crate::discord::Play {
            title: game.title.clone(),
            mods: mods.join(","),
        })
    }

    /// Whether the play shows its pause or fail menu, over which the settings panel may
    /// open (ADR-0095).
    fn menu_shown(&self) -> bool {
        self.game.is_some() && self.menu_shown
    }

    /// Blocks the Windows key as the play's state asks.
    fn follow_play(&mut self, snapshot: &PlaySnapshot) {
        self.menu_shown = match snapshot.state {
            PlayState::Paused | PlayState::Failed => true,
            // Left from its menu, which leaves with it.
            PlayState::Exited => snapshot.menu.visible,
            _ => false,
        };
        self.win_key.set_blocked(
            self.input.disable_win_key && blocks_win_key(snapshot.state, snapshot.is_break_time),
        );
    }

    /// Lets the play on top follow `events` the settings panel takes over its menu.
    fn follow_covered(&mut self, events: &[InputEvent]) {
        if let Some(game) = self.game.as_mut()
            && game.ending == Ending::Playing
        {
            game.session.follow_covered(events);
        }
    }

    /// Runs the play on top with `events`.
    /// Ticks the play; returns the interface sounds its menu asked for (ADR-0157).
    fn tick_game(
        &mut self,
        now_ns: u64,
        events: &[InputEvent],
        snapshot: &mut PlaySnapshot,
    ) -> MenuCues {
        let Some(game) = self
            .game
            .as_mut()
            .filter(|game| game.ending == Ending::Playing)
        else {
            // The play's last picture stays up while it leaves: every slot of the snapshot
            // needs it, or the frames would take turns between it and older ones.
            if now_ns < self.last_until_ns {
                snapshot.clone_from(&*self.last_play);
            }
            return MenuCues::default();
        };
        let audio = &mut self.audio;
        let (output, music) = (audio.output.read(), audio.music.read());
        game.session.tick(
            now_ns,
            events,
            output,
            music,
            &mut audio.player,
            &mut audio.mixer,
            snapshot,
        );
        // A passed attempt's replay is saved as it passes, as lazer imports the score on
        // completion: quitting before the results or retrying keeps it. A failed one comes
        // when the fail menu's button saves it (ADR-0084).
        if let Some(attempt) = game.session.take_finished_attempt() {
            self.loader.free(Trash::Replay(ReplayJob {
                attempt,
                beatmap: Arc::clone(&game.beatmap),
                ended: SystemTime::now(),
                play_id: game.id,
            }));
        }
        if play_over(snapshot.state) {
            game.ending = Ending::Sounds;
            (*self.last_play).clone_from(snapshot);
            self.last_until_ns = now_ns + LAST_PLAY_NS;
        }
        self.follow_play(snapshot);
        snapshot.menu_cues
    }

    /// The practice key over the play goes down or up (ADR-0265).
    fn hold_practice(&mut self, down: bool, now_ns: u64) {
        if let Some(game) = self
            .game
            .as_mut()
            .filter(|game| game.ending == Ending::Playing)
        {
            game.session.hold_practice(down, now_ns);
        }
    }

    /// The window is `width` × `height` points.
    fn set_size(&mut self, width: f32, height: f32) {
        self.points = [width, height];
        if let Some(game) = &mut self.game {
            game.session.set_layout(PlayfieldLayout::new(width, height));
        }
    }

    /// Hands changed settings to the audio thread and to the next play (ADR-0048). Does
    /// not block; allocates only to ask for another output (ADR-0089).
    fn apply_settings(&mut self, settings: &Settings, muted: bool) {
        self.pause_menu = (
            settings.gameplay.pause_menu_style,
            settings.gameplay.pause_menu_scale,
            settings.general.colour_scheme,
        );
        self.effects = settings.general.effects;
        self.hold_ns = hold_ns(settings);
        self.restart_animation = settings.gameplay.restart_animation;
        self.practice = settings.gameplay.practice;
        self.reskin_now = settings.skin.apply_in_play == crate::settings::model::ReskinTiming::Now;
        if let Some(game) = &mut self.game {
            style_menu(&mut game.session, self.pause_menu, game.stable_pause);
            game.session.set_menu_effects(self.effects);
            game.session.set_hold_ns(self.hold_ns);
            game.session.set_restart_animation(self.restart_animation);
            game.session
                .set_practice_allowed(self.practice && !game.watched);
        }
        let audio = &mut self.audio;
        audio.volumes.sync(
            Volumes::of(&settings.audio).muted(muted),
            &mut audio.mixer,
            &mut audio.player,
            &mut audio.previews,
        );
        // One output at a time, and none under a play: its clock follows the output.
        if !self.switching
            && self.game.is_none()
            && output::output_changed(&settings.audio, &self.requested)
            && let Some(link) = &mut self.output
        {
            // Allocates, as the player picked another device or buffer; a full ring asks
            // again on the next tick.
            if link
                .request(Request::Open(Box::new(settings.audio.clone())))
                .is_ok()
            {
                self.requested.clone_from(&settings.audio);
                self.switching = true;
            }
        }
        // A play copies these when it starts (ADR-0049 for the bindings).
        self.input.bindings = settings.input.bindings;
        // The open device's own offset, or the global one (ADR-0231); follows an output switch
        // on the next tick. No allocation: a map lookup by the device's key.
        self.input.offsets.global_ms = settings.timing.effective_offset(&self.audio.device.key);
        self.input.mouse_buttons = settings.gameplay.mouse_buttons;
        self.input.disable_win_key = settings.gameplay.disable_win_key;
    }

    /// Sends the miss browser's preview requests to the loader and passes the previews it
    /// makes to the draw thread (ADR-0249). Navigation: allocates when a miss is picked.
    fn miss_previews(&mut self, now_ns: u64, state: &mut ShellState) {
        state.want_preview(now_ns);
        if let Some(request) = state.take_preview_request() {
            let options = state.play_options();
            if !self
                .loader
                .request_preview(request.clone(), options, self.audio.sample_rate)
            {
                state.return_preview_request(request);
            }
        }
        while let Some(message) = state.poll_preview() {
            let crate::miss_preview::PreviewMessage { id, result } = message;
            match result {
                Ok(ready) if state.preview_wanted(id) => {
                    let crate::miss_preview::PreviewReady { scene, frames } = *ready;
                    let span = frames.span();
                    match self.previews.push(MissPreview { id, scene, frames }) {
                        Ok(()) => state.preview_ready(id, span, now_ns),
                        Err(rtrb::PushError::Full(preview)) => {
                            self.loader.free(Trash::Other(Box::new(preview)));
                            state.preview_failed(id, now_ns);
                        }
                    }
                }
                Ok(ready) => self.loader.free(Trash::Other(ready)),
                Err(_) => state.preview_failed(id, now_ns),
            }
        }
    }

    /// Takes requests, prepared plays and track events; ends a quit play. Allocates only
    /// when a play is asked for, starts or ends; logs and frees on the loader thread.
    fn advance(&mut self, now_ns: u64, state: &mut ShellState) {
        self.end_game(now_ns, state);
        while let Some(path) = self.loader.saved_replay() {
            if let Some(older) = state.replay_saved(path, now_ns) {
                self.loader.free(Trash::Path(older));
            }
        }
        state.take_results_details(now_ns);
        self.miss_previews(now_ns, state);
        self.switch_output();
        let live = !(self.switching || self.no_output);
        self.audio_feed.follow(live.then(|| self.audio.reading()));
        if !self.no_output {
            state.set_no_audio(false);
        }
        self.intro_sound(state);
        self.player_model(now_ns, state);
        let commands = state.take_music_commands();
        self.menu_music(now_ns, state, commands);
        state.set_menu_track(self.music_at);
        let track_ms = self.menu_track_ms(now_ns);
        state.set_menu_track_ms(track_ms);
        let mut spectrum = [0.0; slam_audio::SPECTRUM_BINS];
        let heard = self.menu_spectrum(now_ns, &mut spectrum);
        state.set_menu_spectrum(heard.then_some(&spectrum));
        self.tell_player(state, track_ms);
        let noted = state.take_ui_sounds();
        let at = state.ui_sounds.at();
        let skin = state.menu_skin().cloned();
        self.ui_sounds
            .follow(&state.live_settings().audio, skin.as_ref());
        self.ui_sounds
            .play(now_ns, noted, at, &mut self.audio.mixer);
        self.sounds_page(state);
        if let Some(kind) = state.take_feedback_request() {
            crate::feedback::open(kind);
        }
        if let Some(link) = &mut self.output {
            if let Some(settings) = state.take_device_list_request() {
                // A full ring drops it: the screen keeps the list it has.
                let _ = link.request(Request::List(Box::new(settings.clone())));
            }
            if let Some(mut list) = link.list() {
                state.set_devices(&mut list);
            }
        }
        // Tried until the queue takes it, while no play owns the track.
        if self.track_reset
            && self.game.is_none()
            && slam_play::fail::reset_track(&mut self.audio.player).is_ok()
        {
            self.track_reset = false;
        }
        if state.take_track_stop() {
            // A failed command leaves the track playing under the song select.
            let _ = self.audio.player.pause();
            // The results go: the track loses the play's mods.
            self.track_reset = true;
        }
        // From the song select, or the results playing their beatmap again.
        let request = match state.take_play_request() {
            Some((set, difficulty)) => Some(state.file(set, difficulty).cloned()),
            None => state
                .take_retry_request()
                .then(|| state.last_file().cloned()),
        };
        if let Some(map) = request {
            self.next_request += 1;
            let asked = match map {
                // A play started on a closed output would never hear its track.
                Some(map) if self.game.is_none() && !self.switching && !self.no_output => {
                    // The mods the profile offers, before they reach the beatmap.
                    let options = PlayOptions {
                        mods: state.rules().offered_mods(state.selected_mods()),
                        ..state.play_options()
                    };
                    self.play_requested = Some((self.next_request, options.clone(), state.rules()));
                    self.loader
                        .request(self.next_request, map, options, self.audio.sample_rate)
                }
                Some(_) if self.no_output => {
                    tracing::warn!("play: not started, no audio output is open");
                    state.ui_sounds.push(crate::menu_sounds::MenuSound::Denied);
                    state.set_no_audio(true);
                    false
                }
                Some(_) if self.switching => {
                    tracing::warn!("play: not started, the audio output is being switched");
                    false
                }
                _ => false,
            };
            if asked {
                self.free_pending();
                self.pending = Pending::Preparing(self.next_request);
            } else {
                state.finish_loading(now_ns, None);
            }
        }
        self.ask_reskin(state);
        let loaded = match self.loader.poll() {
            Some(loaded) if matches!(self.reskin, Reskin::Preparing(id, ..) if id == loaded.id) => {
                self.take_reskin(loaded);
                None
            }
            other => other,
        };
        self.apply_reskin();
        if let Some(loaded) = loaded {
            let current = matches!(self.pending, Pending::Preparing(id) if id == loaded.id);
            match loaded.result {
                Ok(mut prepared) if current && state.is_loading() => {
                    let audio = std::mem::take(&mut prepared.audio);
                    let track = audio.clone();
                    match self.audio.player.load(TrackSource::File(audio)) {
                        Ok(generation) => {
                            self.track = Some(track);
                            self.pending = Pending::Track {
                                id: loaded.id,
                                prepared,
                                generation,
                                since_ns: now_ns,
                                opened: false,
                            }
                        }
                        Err(error) => {
                            self.loader.free(Trash::Prepared(prepared));
                            self.loader.free(Trash::TrackCommand(error));
                            self.pending = Pending::Idle;
                            state.finish_loading(now_ns, None);
                        }
                    }
                }
                // Cancelled, or an older request's.
                Ok(prepared) => {
                    self.loader.free(Trash::Prepared(prepared));
                    if current {
                        self.pending = Pending::Idle;
                    }
                }
                // The loader logged it.
                Err(message) => {
                    self.loader.free(Trash::Message(message));
                    if current {
                        self.pending = Pending::Idle;
                        if state.is_loading() {
                            state.finish_loading(now_ns, None);
                        }
                    }
                }
            }
        }
        if let Pending::Track {
            id,
            generation,
            since_ns,
            opened,
            ..
        } = self.pending
        {
            if !state.is_loading() {
                self.free_pending();
                return;
            }
            let event = if opened {
                None
            } else {
                self.audio.player.poll_event()
            };
            match event {
                Some(MusicEvent::Loaded { generation: g, .. }) if g == generation => {
                    if let Pending::Track { opened, .. } = &mut self.pending {
                        *opened = true;
                    }
                    // The screen before play may go now (ADR-0190).
                    let starts_in_break = match &self.pending {
                        Pending::Track { prepared, .. } => starts_in_break(&prepared.beatmap),
                        _ => false,
                    };
                    state.set_play_prepared(now_ns, starts_in_break);
                    self.start_when_allowed(state, id, now_ns);
                }
                None if opened => self.start_when_allowed(state, id, now_ns),
                Some(event @ MusicEvent::Failed { generation: g, .. }) => {
                    self.loader.free(Trash::Music(event));
                    if g == generation {
                        self.free_pending();
                        state.finish_loading(now_ns, None);
                    }
                }
                Some(MusicEvent::Loaded { .. }) => {}
                None if now_ns.saturating_sub(since_ns) > TRACK_TIMEOUT_NS => {
                    self.free_pending();
                    state.finish_loading(now_ns, None);
                }
                None => {}
            }
        }
    }

    /// Asks the loader for the running play again when the settings panel closed with
    /// changes to what it was prepared with (ADR-0096). Allocates, on that event only.
    fn ask_reskin(&mut self, state: &mut ShellState) {
        // Kept until a play is on: one still loading may have read the skin before it
        // changed on disk (ADR-0200), and compares what it was prepared with once it starts.
        if !state.settings_changed {
            return;
        }
        let Some(game) = &self.game else {
            return;
        };
        state.settings_changed = false;
        let (Some(map), Some(loaded_with)) = (&game.map, &game.options) else {
            return;
        };
        if game.ending != Ending::Playing {
            return;
        }
        let options = PlayOptions {
            mods: loaded_with.mods.clone(),
            // Another profile is for the next play: this one goes on by its rules.
            rules: loaded_with.rules,
            ..state.play_options()
        };
        if options == *loaded_with {
            // Back to the play's own look: what was coming or waiting is not wanted. A
            // result still coming finds no request and is freed.
            if let Reskin::Ready(prepared, ..) = std::mem::replace(&mut self.reskin, Reskin::Idle) {
                self.loader.free(Trash::Prepared(prepared));
            }
            return;
        }
        if let Reskin::Preparing(_, wanted, _) | Reskin::Ready(_, wanted, _) = &self.reskin
            && options == *wanted
        {
            return;
        }
        self.next_request += 1;
        if !self.loader.request(
            self.next_request,
            map.clone(),
            options.clone(),
            self.audio.sample_rate,
        ) {
            // The loader's queue is full: asked again on the next tick.
            state.settings_changed = true;
        } else {
            // A newer look wins over one still coming or waiting.
            let id = game.id;
            if let Reskin::Ready(prepared, ..) = std::mem::replace(
                &mut self.reskin,
                Reskin::Preparing(self.next_request, options, id),
            ) {
                self.loader.free(Trash::Prepared(prepared));
            }
        }
    }

    /// Keeps the play prepared again, for [`PlayHost::apply_reskin`].
    fn take_reskin(&mut self, loaded: crate::loader::LoadResult) {
        let Reskin::Preparing(_, options, id) = std::mem::replace(&mut self.reskin, Reskin::Idle)
        else {
            return;
        };
        match loaded.result {
            // The same beatmap only: a file changed on disk would not match the session's
            // objects.
            Ok(prepared)
                if self
                    .game
                    .as_ref()
                    .is_some_and(|g| g.id == id && g.beatmap.hash == prepared.beatmap_hash) =>
            {
                self.reskin = Reskin::Ready(prepared, options, id);
            }
            Ok(prepared) => self.loader.free(Trash::Prepared(prepared)),
            // The loader logged it; the play keeps its look.
            Err(message) => self.loader.free(Trash::Message(message)),
        }
    }

    /// Gives the running play the scene and samples prepared again, at once or once it
    /// shows its pause or fail menu by `skin.apply_in_play` (ADR-0096, ADR-0202); the rest
    /// goes back to the loader to free. Allocates as the scene goes to the draw thread, on
    /// that event only.
    fn apply_reskin(&mut self) {
        let stale = matches!(&self.reskin, Reskin::Ready(_, _, id)
            if self.game.as_ref().is_none_or(|g| g.id != *id));
        // In the middle of the play only with `skin.apply_in_play = now` (ADR-0202), and not
        // for a play on its way out.
        let now = self.menu_shown()
            || (self.reskin_now
                && self
                    .game
                    .as_ref()
                    .is_some_and(|g| g.ending == Ending::Playing));
        // The scene and the samples change together: without room for the scene, neither
        // does until the draw thread takes the last one.
        if !matches!(self.reskin, Reskin::Ready(..))
            || (!stale && (!now || self.scenes.slots() == 0))
        {
            return;
        }
        let Reskin::Ready(prepared, options, id) =
            std::mem::replace(&mut self.reskin, Reskin::Idle)
        else {
            return;
        };
        let Some(game) = self.game.as_mut().filter(|g| g.id == id) else {
            self.loader.free(Trash::Prepared(prepared));
            return;
        };
        let Prepared {
            beatmap,
            mods,
            audio,
            mut sounds,
            mut scene,
            background_name,
            beatmap_hash,
            beatmap_bytes,
            live_pp,
            ..
        } = *prepared;
        // A calculator that runs already has the play's judgements.
        let mut live_pp = live_pp;
        if !game.session.has_live_pp() {
            game.session.set_live_pp(live_pp.take());
        }
        // A full mixer queue leaves a looping voice to the next update's retried stops.
        let _ = game
            .session
            .replace_samples(&mut sounds, &mut self.audio.mixer);
        // The play goes on behind the new look: its background stays at its dim instead of
        // fading in from white again (ADR-0202). The looping voices stopped here start again
        // on the next update with the new samples, as the rules keep them alive.
        scene.settle_background();
        scene.settle_hud();
        game.stable_pause = scene.stable_pause_sizes();
        style_menu(&mut game.session, self.pause_menu, game.stable_pause);
        let (skip_element, skip_size) = scene.skip_button();
        game.session.set_skip_button(skip_element, skip_size);
        game.session.set_menu_placement(scene.menu_placement());
        game.session.set_skip_style(scene.skip_style());
        game.session.set_service_options(scene.service_options());
        game.session.set_hold_ns(self.hold_ns);
        if let Err(rtrb::PushError::Full((_, scene))) = self.scenes.push((game.id, scene)) {
            // Room was checked above; the update thread is the only producer.
            self.loader.free(Trash::Other(Box::new(scene)));
        }
        game.options = Some(options);
        self.loader.free(Trash::Other(Box::new((
            beatmap,
            mods,
            audio,
            sounds,
            background_name,
            beatmap_hash,
            beatmap_bytes,
            live_pp,
        ))));
    }

    /// Moves a quit play along: its sounds stop and its screen goes; once the mixer has
    /// let go of its samples, the loader frees the session.
    fn end_game(&mut self, now_ns: u64, state: &mut ShellState) {
        let mixer = &mut self.audio.mixer;
        if let Some(game) = &mut self.game
            && game.ending == Ending::Sounds
            // A full queue retries on the next tick.
            && game.session.stop_sounds(mixer)
            && mixer.stop_all().is_ok()
            && let Some(mut game) = self.game.take()
        {
            self.win_key.set_blocked(false);
            // The results come from the session before it retires.
            let results = game.session.results().map(|r| {
                let date = crate::local_time::now_text();
                results::results_data(
                    game.id,
                    std::mem::take(&mut game.title),
                    game.mods,
                    &r,
                    &self.localizer,
                    results::extra(
                        &game.info,
                        crate::replays::PLAYER_NAME,
                        &date,
                        game.session.health_curve(),
                        game.session.hit_offsets(),
                        &self.localizer,
                    ),
                    results::header(
                        &game.info,
                        crate::replays::PLAYER_NAME,
                        &if game.session.practised() {
                            self.localizer
                                .format("results-b-practice", None)
                                .into_owned()
                        } else {
                            date.clone()
                        },
                        &game.mods,
                    ),
                )
            });
            // The track plays on under the results, as in lazer; a failed command leaves it
            // playing under the song select.
            if results.is_none() {
                let _ = self.audio.player.pause();
            }
            // A failed play leaves the track stopped and filtered, a play with rate mods
            // sped up; the next play resets it too, but the song select may play it before.
            // Under the results the track keeps the mods until they go, as lazer's
            // `Player.OnExiting` resets it (ADR-0055).
            self.track_reset = results.is_none();
            if let Some(map) = game.map.take() {
                let offset = game.session.beatmap_offset();
                // The hits must be the player's: with Autopilot they are.
                let judged = !game
                    .mods
                    .iter()
                    .any(|m| matches!(m.as_str(), "AT" | "RX" | "CN"));
                let timing = judged.then(|| game.session.timing()).flatten();
                state.note_play_end(map, offset, timing);
            }
            state.leave_play(now_ns, results);
            // Two quits in a row on a stuck mixer: the older session goes anyway.
            if let Some(old) = self.retiring.replace(Retiring {
                session: game.session,
                beatmap: game.beatmap,
                idle_since: None,
            }) {
                self.loader.free(old.into_trash());
            }
        }
        if let Some(retiring) = &mut self.retiring {
            // The session still holds every sample: these only drop references.
            mixer.collect();
            if mixer.stats().active_voices.load(Ordering::Acquire) == 0 {
                let since = *retiring.idle_since.get_or_insert(now_ns);
                if now_ns.saturating_sub(since) >= VOICES_IDLE_NS {
                    mixer.collect();
                    if let Some(retiring) = self.retiring.take() {
                        self.loader.free(retiring.into_trash());
                    }
                }
            } else {
                retiring.idle_since = None;
            }
        }
    }

    /// Takes the output the output thread opened, once no play, play's preparation or
    /// play's track waits on the old one (ADR-0089; the preparation's samples are at the old
    /// output's rate, ADR-0102): the track plays on from where the old output left it, with its
    /// rate. The old handles go to the output thread to be freed: their player joins its
    /// decoder. Allocates only then.
    fn switch_output(&mut self) {
        let Some(link) = &mut self.output else {
            return;
        };
        if let Some(old) = self.retired.take()
            && let Err(Request::Retire(old)) = link.request(Request::Retire(old))
        {
            self.retired = Some(old);
        }
        if !self.switching
            || self.retired.is_some()
            || self.game.is_some()
            || matches!(self.pending, Pending::Preparing(_) | Pending::Track { .. })
        {
            return;
        }
        let mut new = match link.opened() {
            None => return,
            Some(output::Opened::Lost) => {
                self.switching = false;
                self.no_output = true;
                return;
            }
            Some(output::Opened::Asked(new) | output::Opened::Previous(new)) => new,
        };
        self.switching = false;
        self.no_output = false;
        let music = self
            .audio
            .music
            .read()
            .filter(|m| m.generation == self.audio.player.generation());
        let resume = output::resume_point(self.audio.output.read(), music, new.sample_rate);
        if let (Some(track), Some((frame, playing))) = (&self.track, resume) {
            let player = &mut new.player;
            // A fresh queue takes these; a failure leaves the track stopped.
            let _ = player.set_rate(self.audio.player.rate());
            let _ = player
                .load(TrackSource::File(track.clone()))
                .and_then(|_| player.seek(frame));
            if playing {
                let _ = player.play();
            }
        }
        std::mem::swap(&mut self.audio, &mut new);
        // The new preview decks play at the speed of a new player.
        self.preview_speed = None;
        // Voice ids count anew in the new mixer.
        self.intro_voices = [VoiceId::NONE; 2];
        // The new decks start from nothing: the menu music starts over.
        self.menu_music = MenuMusic::default();
        if let Err(Request::Retire(old)) = link.request(Request::Retire(new)) {
            self.retired = Some(old);
        }
    }

    /// Plays the startup intro's sound when it starts and fades it out with a skip
    /// (ADR-0114). A full queue loses the sound: the intro goes on silent.
    fn intro_sound(&mut self, state: &mut ShellState) {
        let events = state.take_intro_events();
        if self.no_output {
            return;
        }
        for (sample, voice) in self.intro_sounds.iter().zip(&mut self.intro_voices) {
            if events.started
                && let Some(sample) = sample
            {
                let params = VoiceParams {
                    group: VoiceGroup::Effects,
                    ..VoiceParams::default()
                };
                *voice = self
                    .audio
                    .mixer
                    .play_voice(sample, params)
                    .unwrap_or(VoiceId::NONE);
            }
            if events.skipped && *voice != VoiceId::NONE {
                let ramp_ms = slam_ui::intro::SKIP_NS as f64 / 1e6;
                let _ = self.audio.mixer.set_voice_gain(*voice, 0.0, ramp_ms);
            }
        }
    }

    /// Finds the tracks' beatmaps again in a new list: while the library is read it is
    /// published several times, each time in another order.
    fn follow_files(&mut self, files: &Arc<SongFiles>) {
        if Arc::ptr_eq(&self.music_files, files) {
            return;
        }
        // The library thread frees the old one.
        let old = std::mem::replace(&mut self.music_files, Arc::clone(files));
        self.music_at = self.music_at.and_then(|at| moved_to(&old, files, at));
        if let Some(first) = &mut self.first_track
            && let Some(at) = moved_to(&old, files, first.at)
        {
            first.at = at;
        }
    }

    /// Fades every track out and says goodbye (ADR-0257). Returns how long the voice speaks.
    fn say_goodbye(&mut self) -> Duration {
        if self.no_output {
            return Duration::ZERO;
        }
        for player in std::iter::once(&mut self.audio.player).chain(&mut self.audio.previews) {
            menu_music::Deck::fade(player, 0.0, 0.0, LEAVE_MUSIC_MS, slam_audio::Easing::Out);
        }
        let Some(sample) = &self.goodbye else {
            return Duration::ZERO;
        };
        let params = VoiceParams {
            group: VoiceGroup::Effects,
            ..VoiceParams::default()
        };
        if self.audio.mixer.play_voice(sample, params).is_err() {
            return Duration::ZERO;
        }
        let frames = sample.data().len() / usize::from(CHANNELS);
        Duration::from_secs_f64(frames as f64 / f64::from(self.audio.sample_rate))
    }

    /// Plays the menus' music the screens call for (ADR-0090). Allocates only when another
    /// track starts; frees failed tracks' messages on the loader thread.
    fn menu_music(
        &mut self,
        now_ns: u64,
        state: &mut ShellState,
        commands: toolbar::MusicCommands,
    ) {
        // Without an output nothing takes the decks' commands: they would only fill up.
        if self.no_output {
            state.first_track_known = true;
            return;
        }
        for deck in 0..2 {
            while let Some(event) = self.audio.previews[deck].poll_event() {
                match event {
                    MusicEvent::Loaded { generation, length } => {
                        self.menu_music
                            .loaded(deck, generation, length, &mut self.audio.previews);
                    }
                    MusicEvent::Failed { generation, .. } => {
                        self.menu_music
                            .failed(now_ns, deck, generation, &mut self.audio.previews);
                        self.loader.free(Trash::Music(event));
                    }
                }
            }
        }
        let selected = state.selected();
        if selected != self.selection.0 {
            self.selection = (selected, now_ns);
        }
        let settled = now_ns.saturating_sub(self.selection.1) >= SELECTION_DEBOUNCE_NS;
        let gameplay =
            self.game.is_some() || !matches!(self.pending, Pending::Idle) || state.is_loading();
        let want = if !state.live_settings().audio.menu_music
            || gameplay
            || state.intro_holds_music(now_ns)
        {
            Want::Silence
        } else {
            match state.stack().top() {
                // A saved score opened from the song select keeps its music (ADR-0249).
                AppScreen::Results(results) if results.viewed() => Want::Keep,
                AppScreen::Play(_) | AppScreen::Results(_) | AppScreen::Loader(_) => Want::Silence,
                AppScreen::SongSelect => selected
                    .filter(|_| settled)
                    .and_then(|at| Some((at, state.files.get(at.0)?.get(at.1)?)))
                    .and_then(|(at, file)| {
                        Some(Want::Preview {
                            path: file.audio.as_deref()?,
                            preview_ms: file.preview_ms,
                            at,
                        })
                    })
                    .unwrap_or(Want::Keep),
                AppScreen::Menu(_) => Want::Menu,
                // The music of the screen it opened over plays on (ADR-0193).
                AppScreen::SkinBuilder(_) | AppScreen::HudLayouts(_) | AppScreen::HudEditor(_) => {
                    Want::Keep
                }
            }
        };
        self.follow_files(&state.files);
        if state.wants_first_track() {
            state.first_track_known = true;
            if state.live_settings().audio.menu_music {
                let files: &SongFiles = &state.files;
                self.first_track = state
                    .next_track
                    .pick(files, &mut state.rng, None, |rng| random_track(rng, files));
                state.next_track.commit_pick();
                self.music_at = self.first_track.as_ref().map(|picked| picked.at);
            }
        }
        // The background behind the menu follows the music (ADR-0119).
        if matches!(want, Want::Preview { .. }) {
            self.music_at = selected;
        }
        if want != Want::Silence {
            self.player_commands(
                now_ns,
                (&*state.files, &mut state.next_track, &mut state.rng),
                commands,
            );
        }
        self.preview_speed(state);
        let music_at = &mut self.music_at;
        let files: &SongFiles = &state.files;
        let next_track = &mut state.next_track;
        let rng = &mut state.rng;
        let first_track = &mut self.first_track;
        let mut picked_at = None;
        let started = self
            .menu_music
            .tick(now_ns, want, &mut self.audio.previews, |ended| {
                // The one shown since the start, unless the library has changed under it.
                let first = first_track.take().filter(|first| {
                    next_track::picked_at(files, first.at).is_some_and(|at| at.path == first.path)
                });
                let picked = first
                    .or_else(|| next_track.pick(files, rng, ended, |rng| random_track(rng, files)));
                picked_at = picked.as_ref().map(|picked| picked.at);
                picked
            });
        if started {
            next_track.commit_pick();
            *music_at = picked_at;
        } else {
            next_track.abort_pick();
        }
    }

    /// Carries out what the toolbar's player asked of the menu music (ADR-0178): a seek, a
    /// pause or play, and on the main menu the previous and next track (the song select
    /// moves its selection instead, and the music follows).
    fn player_commands(
        &mut self,
        now_ns: u64,
        picker: Picker<'_>,
        commands: toolbar::MusicCommands,
    ) {
        if commands == toolbar::MusicCommands::default() {
            return;
        }
        let decks = &mut self.audio.previews;
        if let Some(share) = commands.seek
            && let Some(length) = self.menu_music.length_ms(decks)
        {
            self.menu_music
                .seek_ms(f64::from(share.clamp(0.0, 1.0)) * length, decks);
        }
        if let Some(ms) = commands.turn_ms {
            self.menu_music.turn_to(now_ns, ms, decks);
        }
        if let Some(ms) = commands.seek_ms {
            self.menu_music.seek_ms(ms, decks);
        }
        if commands.play_pause
            || commands
                .hold
                .is_some_and(|h| h != self.menu_music.is_paused())
        {
            self.menu_music.toggle_pause(now_ns, decks);
        }
        if commands.previous
            && let menu_music::Previous::Started(at) =
                self.menu_music
                    .previous(now_ns, Some(self.player_ms), decks)
        {
            self.music_at = Some(at);
        }
        if commands.next
            && let Some(at) = self.skip_to_next(now_ns, picker)
        {
            self.music_at = Some(at);
        }
    }

    /// The player's Next on the main menu: the queue, else the source (ADR-0232).
    fn skip_to_next(
        &mut self,
        now_ns: u64,
        (files, next_track, rng): Picker<'_>,
    ) -> Option<(usize, usize)> {
        let started = self.menu_music.next(now_ns, &mut self.audio.previews, || {
            next_track.pick(files, rng, None, |rng| random_track(rng, files))
        });
        if started.is_some() {
            next_track.commit_pick();
        } else {
            next_track.abort_pick();
        }
        started
    }

    /// Carries out the picker's side of the tick (it lives in the state, without audio too)
    /// and then what needs the music: a playlist asked to play starts its first track, unless
    /// the song select is on top (it owns the music then: the selection's preview plays, and
    /// the playlist's first track comes when the menu music is next asked for), and the
    /// loader saves changed playlists.
    fn player_model(&mut self, now_ns: u64, state: &mut ShellState) {
        if state.update_player(now_ns) && !self.no_output {
            if state.on_song_select() {
                self.play_on_menu = true;
            } else if let Some(at) = self.skip_to_next(
                now_ns,
                (&*state.files, &mut state.next_track, &mut state.rng),
            ) {
                self.music_at = Some(at);
            }
        }
        if self.play_on_menu && matches!(state.stack().top(), AppScreen::Menu(_)) {
            self.play_on_menu = false;
            if !self.no_output
                && let Some(at) = self.skip_to_next(
                    now_ns,
                    (&*state.files, &mut state.next_track, &mut state.rng),
                )
            {
                self.music_at = Some(at);
            }
        }
        if let Some((path, bytes)) = state.next_track.playlists.take_save()
            && !self.loader.write_file(path, bytes)
        {
            // The loader is behind: asked again on the next tick.
            state.next_track.playlists.mark_dirty();
        }
    }

    /// Tells the toolbar's player what the menu music is doing.
    fn tell_player(&mut self, state: &mut ShellState, track_ms: Option<f64>) {
        let available = !self.no_output && self.menu_music.has_track();
        match track_ms {
            Some(ms) => self.player_ms = ms,
            None if !available => self.player_ms = 0.0,
            None => {}
        }
        let length = self.menu_music.length_ms(&self.audio.previews);
        state.set_now_playing(
            available,
            self.menu_music.is_paused(),
            available.then_some(self.player_ms),
            length,
        );
    }

    /// Gives the preview decks the selected rate mods' tempo and frequency in the song
    /// select, and plain speed elsewhere, as lazer's song select (ADR-0167).
    fn preview_speed(&mut self, state: &ShellState) {
        let want = match state.stack().top() {
            AppScreen::SongSelect => slam_play::fail::mod_track_speed(state.selected_mods()),
            _ => (1.0, 1.0),
        };
        if self.preview_speed == Some(want) {
            return;
        }
        let (tempo, frequency) = want;
        let applied = self
            .audio
            .previews
            .iter_mut()
            .all(|deck| slam_play::fail::apply_mod_track(deck, tempo, frequency).is_ok());
        self.preview_speed = applied.then_some(want);
    }

    /// Where the menu music is heard at `now_ns`, in ms of its track; `None` while nothing
    /// plays. Lock-free reads only.
    fn menu_track_ms(&self, now_ns: u64) -> Option<f64> {
        if self.no_output {
            return None;
        }
        let deck = &self.audio.previews[self.menu_music.active()];
        let output = self.audio.output.read()?;
        let music = deck.position().read()?;
        if music.ended || music.generation != deck.generation() || output.sample_rate == 0 {
            return None;
        }
        let frame = music.track_frame_at(output.output_frame_at(now_ns));
        Some(frame / f64::from(output.sample_rate) * 1000.0)
    }

    /// The menu music's spectrum at `now_ns` into `out` (ADR-0186); false while nothing
    /// plays or the decoder has not measured that far. Lock-free reads only.
    fn menu_spectrum(&self, now_ns: u64, out: &mut [f32; slam_audio::SPECTRUM_BINS]) -> bool {
        if self.no_output {
            return false;
        }
        let deck = &self.audio.previews[self.menu_music.active()];
        let (Some(output), Some(music)) = (self.audio.output.read(), deck.position().read()) else {
            return false;
        };
        // Paused (or waiting for data) the music is silent, as lazer's amplitudes are
        // empty for a channel that does not play.
        if music.ended || music.generation != deck.generation() || !music.anchor.moves() {
            return false;
        }
        let frame = music.track_frame_at(output.output_frame_at(now_ns));
        deck.spectrum().read(deck.generation(), frame, out)
    }

    /// Starts the opened play `id` once the shell lets it (ADR-0190).
    fn start_when_allowed(&mut self, state: &mut ShellState, id: u64, now_ns: u64) {
        if !state.play_may_start(now_ns) {
            return;
        }
        if self.scenes.slots() == 0 {
            // The draw thread has not taken the last scene (a reskin's of the play before,
            // ADR-0096): a play without a scene must not start.
            self.free_pending();
            state.finish_loading(now_ns, None);
        } else if let Pending::Track { mut prepared, .. } =
            std::mem::replace(&mut self.pending, Pending::Idle)
        {
            // Out of the screen before play's black: no flash of the background first.
            if matches!(state.stack().top(), AppScreen::Loader(_)) {
                prepared.scene.settle_background();
            }
            let title = state.last_title().to_owned();
            let info = state.last_info().clone();
            let map = state.last_file().cloned();
            // In the play's own area, as its events come (ADR-0261).
            let [x, y] = state.cursor_points();
            let pointer = [x - self.play_origin[0], y - self.play_origin[1]];
            let offset = map.as_ref().map_or(0.0, |map| state.beatmap_offset(map));
            self.start(id, *prepared, title, info, (map, offset), pointer);
            state.finish_loading(now_ns, Some(id));
        }
    }

    /// Frees a prepared play nobody waits for.
    fn free_pending(&mut self) {
        if let Pending::Track { prepared, .. } = std::mem::replace(&mut self.pending, Pending::Idle)
        {
            self.loader.free(Trash::Prepared(prepared));
        }
    }

    /// Starts `prepared` as play `id` of the beatmap file `map` on its opened track, with
    /// the offset the file last had. Navigation.
    /// Starts the prepared play; `pointer` is the mouse in window points, for the skip
    /// button before the first motion (ADR-0141).
    fn start(
        &mut self,
        id: u64,
        prepared: Prepared,
        title: String,
        info: results::PlayInfo,
        (map, beatmap_offset): (Option<PathBuf>, f64),
        pointer: [f32; 2],
    ) {
        let Prepared {
            beatmap,
            mods,
            sounds,
            scene,
            beatmap_hash,
            beatmap_bytes,
            live_pp,
            ..
        } = prepared;
        let shown_mods = results::mods(&mods);
        // The difficulty as the mods make it, for the results' details (ADR-0161).
        let info = results::PlayInfo {
            difficulty: Some(slam_osu::statistics::adjusted_display_difficulty(
                beatmap.difficulty,
                &mods,
            )),
            rate: mods.rate().rate,
            ..info
        };
        let mut input = LiveInput::new(
            self.input.bindings,
            PlayfieldLayout::new(self.points[0], self.points[1]),
        );
        input.set_mouse_buttons_disabled(!self.input.mouse_buttons);
        // The profile asked with this play's request; a play without one (none is known)
        // takes lazer's, which offers every mod.
        let profile = match &self.play_requested {
            Some((request, _, profile)) if *request == id => *profile,
            _ => RulesProfile::Lazer,
        };
        let session = Box::new(PlaySession::new(
            &beatmap,
            &mods,
            profile,
            &self.audio.player,
            input,
            sounds,
            Offsets {
                beatmap_ms: beatmap_offset,
                ..self.input.offsets
            },
        ));
        let mut session = session;
        session.set_live_pp(live_pp);
        let stable_pause = scene.stable_pause_sizes();
        style_menu(&mut session, self.pause_menu, stable_pause);
        session.set_menu_placement(scene.menu_placement());
        let (skip_element, skip_size) = scene.skip_button();
        session.set_skip_button(skip_element, skip_size);
        session.set_skip_style(scene.skip_style());
        session.set_service_options(scene.service_options());
        session.set_hold_ns(self.hold_ns);
        session.set_pointer(slam_osu::Vec2::new(pointer[0], pointer[1]));
        session.set_menu_effects(self.effects);
        session.set_restart_animation(self.restart_animation);
        // Autoplay is watched, not practised.
        let watched = mods.get("AT").is_some();
        session.set_practice_allowed(self.practice && !watched);
        let replay_beatmap = Arc::new(ReplayBeatmap {
            hash: beatmap_hash,
            map: beatmap,
            bytes: beatmap_bytes,
            name: map.as_ref().map_or_else(String::new, |map| {
                map.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            }),
        });
        self.loader.free(Trash::Other(Box::new(mods)));
        // The caller checked for a free slot.
        let _ = self.scenes.push((id, scene));
        self.game = Some(Game {
            session,
            ending: Ending::Playing,
            id,
            title,
            info,
            mods: shown_mods,
            map,
            beatmap: replay_beatmap,
            stable_pause,
            watched,
            options: self
                .play_requested
                .take()
                .and_then(|(request, options, _)| (request == id).then_some(options)),
        });
    }
}

/// What choosing the next track needs: the library, the picker and the generator.
type Picker<'a> = (&'a SongFiles, &'a mut NextTrack, &'a mut u64);

/// The update thread's side.
struct Shell {
    state: ShellState,
    /// The scripted walk through the screens, under `SLAM_TOUR` (`crate::tour`).
    tour: Option<crate::tour::Tour>,
    /// The engine's counters, for the tour's frame rate.
    counters: Arc<slam_engine::EngineCounters>,
    /// Its tick's events and the player's.
    tour_events: Vec<InputEvent>,
    /// The Discord status (ADR-0170).
    discord: crate::discord::Discord,
    /// Without an audio output, the song select does not play.
    host: Option<PlayHost>,
    /// Surface size in pixels the draw thread last drew at, see [`pack_size`].
    surface: Arc<AtomicU64>,
    layout_size: u64,
    /// The window's pixels per point: input arrives in points, the surface is in pixels.
    scale: WindowScale,
    /// The scale the layouts were made for.
    pixels_per_point: f32,
    /// Set when the menu quits; the window closes then.
    exited: Arc<AtomicBool>,
    /// The window was asked to close (ADR-0257).
    close: slam_input::CloseRequest,
    /// When the game began to go black.
    leaving_since: Option<u64>,
    /// When the goodbye has been said.
    goodbye_until: Option<Instant>,
    /// Hides the OS cursor while a cursor of our own is shown (ADR-0124).
    os_cursor: CursorVisibility,
    /// Changes the draw thread's rate (ADR-0047).
    draw_rate: DrawRateControl,
    rate_switch: DrawRateSwitch,
    /// Changes this thread's own rate (ADR-0048).
    update_rate: AppliedUpdateRate,
    /// The menu scale shown, on its way to the setting's (ADR-0230).
    ui_scale: ScaleMotion,
    /// Writes the settings file on its own thread; without a settings folder, `None`.
    saver: Option<SaveLink>,
    /// The interface language in force (ADR-0091).
    language: language::AppliedLanguage,
    /// Typed text is on in the menus and off during plays (ADR-0065).
    text_input: TextInput,
    /// The tick's events without the mouse side buttons, while they are off (ADR-0167).
    side_filtered: Vec<InputEvent>,
    /// Screen scaling: the area, the events moved into it and into the play's own, and the
    /// corners of the two in window points.
    scaling: crate::screen_scaling::ScreenScaling,
    /// The pointer in the window's points, and whether the area's and the play's corner have
    /// moved this tick.
    pointer: Option<[f32; 2]>,
    origins_moved: [bool; 2],
    area_events: Vec<InputEvent>,
    play_events: Vec<InputEvent>,
    area_origin: [f32; 2],
    play_origin: [f32; 2],
    /// What the layouts were made for: the window, its area and the play's.
    laid_out_for: Option<[Extent; 3]>,
    /// Relative mouse mode and sensitivity, for the input thread (ADR-0069).
    mouse: MouseSettings,
    /// Mode, display and sizes of the window, for the input thread (ADR-0070).
    window: WindowSettings,
    /// The window state last handed to `window`, or switched to by the window itself.
    window_sent: WindowState,
    /// The windowed position last handed to `window` or reported by it (ADR-0073).
    position_sent: [f32; 2],
    /// When to save a size, display or position the window reported, once it stops
    /// changing; `None` when nothing waits.
    window_save_at: Option<u64>,
}

impl Shell {
    /// Remakes the layouts when the surface size or the window's scale changed.
    fn follow_surface(&mut self) {
        let size = self.surface.load(Ordering::Relaxed);
        let ppp = self.scale.pixels_per_point();
        let window = Extent::new((size >> 32) as u32, (size & 0xffff_ffff) as u32);
        // A minimised window may report 0×0: keep the last layout.
        if window.is_empty() {
            return;
        }
        // The screens are laid out for their area of the window (ADR-0261), the play for
        // its own.
        let frame = self.scaling.frame();
        let part = |mode| {
            frame.area(mode, window).map_or(([0.0; 2], window), |area| {
                (
                    [area.x as f32 / ppp, area.y as f32 / ppp],
                    Extent::new(area.width, area.height),
                )
            })
        };
        let (area_origin, area) = part(crate::settings::ScalingMode::Everything);
        let (play_origin, play) = match part(crate::settings::ScalingMode::Gameplay) {
            (_, whole) if whole == window => ([0.0; 2], area),
            own => own,
        };
        self.origins_moved = [
            self.area_origin != area_origin,
            self.play_origin != play_origin,
        ];
        (self.area_origin, self.play_origin) = (area_origin, play_origin);
        if let Some(host) = &mut self.host {
            host.play_origin = play_origin;
        }
        let wanted = Some([window, area, play]);
        if wanted != self.laid_out_for || ppp != self.pixels_per_point {
            // The screens keep their layout while only the play's area moves.
            let screens = self.laid_out_for.map(|[_, area, _]| area) != Some(area)
                || ppp != self.pixels_per_point;
            self.laid_out_for = wanted;
            self.layout_size = size;
            self.pixels_per_point = ppp;
            if screens {
                self.state.set_pixels_per_point(ppp);
                self.state.set_size(area.width as f32, area.height as f32);
            }
            if let Some(host) = &mut self.host {
                host.set_size(play.width as f32 / ppp, play.height as f32 / ppp);
            }
        }
    }

    /// Keeps the window and the settings in step (ADR-0070, ADR-0073). The window's
    /// handle is the truth: a mode the window switched to by itself (Alt+Enter, F11) is
    /// taken into the settings even if its [`InputKind::WindowMode`] report was lost to a
    /// full ring, and a settings change racing a switch loses to it rather than
    /// overwriting it. Sizes, displays and positions the player gave the window are taken
    /// too and saved [`WINDOW_SAVE_DELAY_NS`] after the last change, as dragging reports
    /// one every frame. A few atomic loads per tick; a lock and an allocation only on
    /// changes.
    fn sync_window(&mut self, now_ns: u64) {
        let actual = self.window.get();
        let position = self.window.position();
        if actual != self.window_sent || position != self.position_sent {
            self.window_reported((actual, position), now_ns);
        }
        self.state.set_title_bar(self.window.title_bar());
        let rate = self.host.as_ref().map_or(0, |host| host.audio.sample_rate);
        self.state.set_audio_rate(rate);
        if let Some(host) = &self.host {
            self.state.set_output_device(&host.audio.device);
        }
        let live = *self.state.live_window();
        self.window
            .set_minimise_on_focus_loss(live.minimise_on_focus_loss);
        // The position goes first: the window reads it after the word (ADR-0073).
        if live.windowed_position != self.position_sent {
            self.window.set_position(live.windowed_position);
            // Not read back: a move of the window meanwhile is reported next tick.
            self.position_sent = slam_input::clamp_position(live.windowed_position);
        }
        let wanted = live.state();
        if wanted != self.window_sent {
            match self.window.compare_and_set(self.window_sent, wanted) {
                Ok(stored) => self.window_sent = stored,
                Err(found) => self.window_reported((found, self.position_sent), now_ns),
            }
        }
        if self.window_save_at.is_some_and(|at| now_ns >= at) {
            self.window_save_at = None;
            self.state.save_settings();
        }
    }

    /// Takes what the window changed by itself since the state and position last sent.
    fn window_reported(&mut self, after: (WindowState, [f32; 2]), now_ns: u64) {
        let before = (self.window_sent, self.position_sent);
        (self.window_sent, self.position_sent) = after;
        if self.state.window_reported(before, after) {
            self.window_save_at = Some(now_ns.saturating_add(WINDOW_SAVE_DELAY_NS));
        }
    }

    /// Tells the Discord status what the player does; sends only on a change.
    fn follow_discord(&mut self) {
        use crate::discord::Scene;
        let Some(localizer) = self.state.localizer.as_deref() else {
            return;
        };
        let menu_shown = self.host.as_ref().is_some_and(PlayHost::menu_shown);
        let scene = match self.state.stack.top() {
            AppScreen::Menu(_)
            | AppScreen::SkinBuilder(_)
            | AppScreen::HudLayouts(_)
            | AppScreen::HudEditor(_) => Scene::Menu,
            AppScreen::SongSelect => Scene::SongSelect,
            AppScreen::Results(_) => Scene::Results,
            AppScreen::Loader(_) => Scene::SongSelect,
            AppScreen::Play(id) if menu_shown => Scene::Paused(*id),
            AppScreen::Play(id) => Scene::Playing(*id),
        };
        let host = self.host.as_ref();
        self.discord.follow(
            self.state.settings().general.discord_presence,
            scene,
            || host.and_then(PlayHost::discord_play).unwrap_or_default(),
            localizer,
        );
    }

    /// Asks for the draw rate the visible screens call for, hands changed settings to the
    /// threads that use them (ADR-0048) and to the saver. Neither blocks nor touches the
    /// disk; allocates only to ask for another output (ADR-0089) and when the rules profile
    /// changes ([`ShellState::sync_rules`]).
    fn apply_settings(&mut self, now_ns: u64) {
        // The settings screen's edits count at once, not when it closes (ADR-0230).
        self.update_rate.sync(self.state.live_settings());
        let input = self.state.live_input();
        self.mouse.set_relative(input.high_precision_mouse);
        self.mouse.set_sensitivity(input.sensitivity);
        if let Some(host) = &mut self.host {
            host.apply_settings(self.state.live_settings(), self.state.volume_muted());
            if let Some(game) = &mut host.game {
                game.session.set_menu_motion(self.state.theme());
            }
        }
        self.state.sync_rules();
        // The menus follow the scale setting smoothly (ADR-0230); off with the animations.
        let live = self.state.live_settings();
        let mut theme = interface_theme(live, live.general.menu_scale);
        let duration_ns = match theme.animations {
            slam_ui::theme::Animations::Off => 0,
            _ => Theme::ns(theme.ui_scale_ms),
        };
        self.ui_scale
            .set_target(live.general.menu_scale, now_ns, duration_ns);
        theme.set_ui_scale(self.ui_scale.value(now_ns, duration_ns));
        if self
            .language
            .apply(self.state.live_settings(), self.state.rows(), theme)
        {
            // The open screen's device list in the new language too.
            self.state.relist_devices();
            self.state.measure_pin_menu();
        }
        // Update the input layout while the view thread prepares the matching draw layout.
        // Without that thread the theme stays, so both sides keep the same layout.
        if self.language.lays_out_views() {
            self.state.set_theme(theme);
        }
        self.sync_window(now_ns);
        let gameplay = self.state.gameplay_visible(now_ns);
        if let Some(mode) = self.rate_switch.next(
            gameplay,
            self.state.settings_screen().is_some(),
            &self.state.live_settings().frame,
        ) {
            // Validated when the settings were read.
            let _ = self.draw_rate.set_mode(mode);
        }
        if let Some(request) = self.state.take_save_request()
            && let Some(saver) = &mut self.saver
            && let Err(request) = saver.request(request)
        {
            self.state.requeue_save_request(request);
        }
        if let Some(saver) = &mut self.saver
            && let Some((path, bytes)) = self.state.notifications.history.take_save()
            && !saver.request_file(path, bytes)
        {
            self.state.notifications.history.mark_dirty();
        }
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/Containers/ScalingContainer.cs (TRANSITION_DURATION)
/// How long the scaled area takes to a new size or place, ms.
const SCALING_MS: f32 = 500.0;

/// Events of a tick the side-button filter keeps room for; one tick has far fewer.
const SIDE_FILTER_CAPACITY: usize = 256;

/// Whether `event` is a press or release of a mouse side button.
fn is_side_button(event: &InputEvent) -> bool {
    matches!(
        event.kind,
        InputKind::MouseButton {
            button: MouseButton::X1 | MouseButton::X2,
            ..
        }
    )
}

/// `events` without the mouse side buttons. Copies into `scratch` only when there is one to
/// drop, so a tick without them does not touch it.
fn without_side_buttons<'a>(
    events: &'a [InputEvent],
    scratch: &'a mut Vec<InputEvent>,
) -> &'a [InputEvent] {
    if !events.iter().any(is_side_button) {
        return events;
    }
    scratch.clear();
    scratch.extend(events.iter().filter(|e| !is_side_button(e)));
    scratch
}

impl Shell {
    /// Begins to leave: the logo takes its leave, the music fades and the voice says goodbye
    /// (ADR-0257). At once without animations, and while the intro is over the desktop.
    fn leave(&mut self, now_ns: u64) {
        if self.leaving_since.is_some() || self.exited.load(Ordering::Relaxed) {
            return;
        }
        let animated =
            self.state.live_settings().general.animations != slam_ui::theme::Animations::Off;
        if !animated || self.state.intro.is_some() {
            self.exited.store(true, Ordering::Relaxed);
            return;
        }
        self.leaving_since = Some(now_ns);
        self.os_cursor.set_hidden(true);
        if let Some(host) = &mut self.host {
            self.goodbye_until = Some(Instant::now() + host.say_goodbye());
        }
    }
}

impl Update for Shell {
    type Snapshot = ShellSnapshot;

    fn tick(&mut self, info: &TickInfo, events: &[InputEvent], snapshot: &mut ShellSnapshot) {
        // First: every slot published carries it, the early returns' too. A switch applied
        // later this tick shows on the next.
        snapshot.language_switch = self.language.switches();
        let now = info.now_ns;
        // Before the layout, and before an early return: every frame has its area.
        let dragging = self
            .state
            .settings_screen()
            .is_some_and(|screen| screen.is_dragging());
        let length = self.state.theme().transition_ns(Theme::ns(SCALING_MS));
        self.scaling
            .follow(&self.state.live_settings().scaling, dragging, now, length);
        snapshot.scaling = self.scaling.frame();
        self.follow_surface();
        if self.close.is_asked() {
            self.leave(now);
        }
        snapshot.leaving_ns = self.leaving_since.map(|since| now.saturating_sub(since));
        if snapshot
            .leaving_ns
            .is_some_and(|ns| ns >= slam_ui::outro::LENGTH_NS)
        {
            self.exited.store(true, Ordering::Relaxed);
        }
        // From the exit on input no longer navigates: the picture goes black as it is.
        if self.leaving_since.is_some() || self.exited.load(Ordering::Relaxed) {
            // Asked again until the mixer has taken every stop.
            if let Some(host) = &mut self.host
                && let Some(game) = &mut host.game
            {
                game.session.stop_sounds(&mut host.audio.mixer);
            }
            return;
        }
        // The tour's keys join the player's (a developer tool: it allocates).
        let toured;
        let mut leave = false;
        let events: &[InputEvent] = match &mut self.tour {
            Some(tour) if self.state.intro_began() => {
                let step = tour.tick(now, self.counters.draw_frames());
                let mut joined = std::mem::take(&mut self.tour_events);
                joined.clear();
                joined.extend_from_slice(events);
                joined.extend_from_slice(step.events);
                if let Some(acronym) = step.select_mod {
                    self.state.select_mod_alone(acronym);
                }
                if step.layouts {
                    self.state.layouts_request = true;
                }
                if step.builder {
                    self.state.builder_request = true;
                }
                if step.exit {
                    leave = true;
                }
                snapshot.tour = tour.capture();
                toured = joined;
                &toured
            }
            _ => events,
        };
        // The mouse side buttons do nothing while they are off: not in the menus, not as
        // gameplay bindings (ADR-0167).
        let events = if self.state.live_settings().input.mouse_side_buttons {
            events
        } else {
            without_side_buttons(events, &mut self.side_filtered)
        };
        // An area that moved from under a still pointer moves it as the player's hand would.
        let [area_moved, play_moved] = self.origins_moved;
        let still = |moved: bool, at: Option<[f32; 2]>| at.filter(|_| moved);
        let area_still = still(area_moved, self.pointer);
        let play_still = still(
            play_moved,
            self.pointer
                .map(|[x, y]| [x - self.area_origin[0], y - self.area_origin[1]]),
        );
        for event in events {
            if let InputKind::MouseMove { x, y } = event.kind {
                self.pointer = Some([x, y]);
            }
        }
        let events = crate::screen_scaling::into_area(
            events,
            self.area_origin,
            area_still,
            now,
            &mut self.area_events,
        );
        let play_events = crate::screen_scaling::into_area(
            events,
            self.play_origin,
            play_still,
            now,
            &mut self.play_events,
        );
        let playing = self.state.playing();
        // The settings panel may open over the pause and fail menus, not over the play
        // itself (ADR-0095); the play's last tick tells which shows.
        self.state
            .set_play_menu(self.host.as_ref().is_some_and(PlayHost::menu_shown));
        // Over the play, the open panel (or the hotkey opening it) takes the input; the
        // play stands still in its menu meanwhile.
        let panel = playing
            && (self.state.settings_open()
                || (self.state.settings_allowed() && self.state.toggles_settings(events)));
        // On from the menus, so the first letter typed on the song select is not lost while
        // the window applies the wish after its next event.
        self.text_input.set_enabled(!playing || panel);
        let navigated = match &mut self.host {
            Some(host) if playing && !panel => {
                let cues = host.tick_game(now, play_events, &mut snapshot.play);
                self.state.note_menu_cues(cues);
                self.state.follow_pointer(events);
                let held = self.state.practice_held();
                self.state.watch_hotkeys(events, now);
                if self.state.practice_held() != held {
                    host.hold_practice(!held, now);
                }
                self.state.watch_volume(events, now);
                self.state.tick(now, &[], snapshot)
            }
            Some(host) if playing => {
                if self.state.practice_held() {
                    self.state.drop_practice_key();
                    host.hold_practice(false, now);
                }
                // The play still follows the keys held, or one released over the panel
                // stays held after it (#324). First, as a release goes before a hold fires
                // on the play's own ticks.
                host.follow_covered(play_events);
                let cues = host.tick_game(now, &[], &mut snapshot.play);
                self.state.note_menu_cues(cues);
                self.state.tick(now, events, snapshot)
            }
            _ => {
                self.state.drop_practice_key();
                self.state.tick(now, events, snapshot)
            }
        };
        if navigated == Navigated::Exit || self.state.take_quit_request() || leave {
            self.leave(now);
            return;
        }
        match &mut self.host {
            Some(host) => host.advance(now, &mut self.state),
            // Nothing plays without an audio output: the song select says so (#317).
            None => {
                if let Some(kind) = self.state.take_feedback_request() {
                    crate::feedback::open(kind);
                }
                // The menu has no track to wait for (ADR-0256).
                self.state.first_track_known = true;
                // The queue and the playlists need no output: they are managed, and a play
                // asked for does nothing (they are saved when an output exists).
                self.state.update_player(now);
                // Saved scores' details come from their own threads (ADR-0248).
                self.state.take_results_details(now);
                // No loader either: the miss browser's saved cursor plays (ADR-0249).
                self.state.want_preview(now);
                if let Some(request) = self.state.take_preview_request() {
                    self.state.preview_failed(request.id, now);
                }
                if self.state.take_play_request().is_some() {
                    tracing::warn!("play: not started, the audio output failed to open");
                    self.state.set_no_audio(true);
                    self.state.finish_loading(now, None);
                }
            }
        }
        self.apply_settings(now);
        snapshot.playfield_border = self.state.live_settings().gameplay.playfield_border;
        snapshot.ui_scale = self.state.theme().ui_scale;
        self.follow_discord();
        let play = self
            .host
            .as_ref()
            .and_then(|host| host.game.as_ref())
            .map(|_| snapshot.play.state);
        self.os_cursor
            .set_hidden(crate::menu_cursor::os_cursor_hidden(
                self.state.live_settings(),
                play,
            ));
    }
}

struct Resources<D: Device> {
    device: D,
    textures: Textures<D::Texture>,
    renderer: SpriteRenderer<D>,
    /// Draws MSDF glyphs.
    text_renderer: SpriteRenderer<D>,
    /// Draws outlined MSDF glyphs (ADR-0114).
    outline_renderer: SpriteRenderer<D>,
    white: AtlasRegion,
    /// The logo's images (ADR-0186); `None` if they failed to load.
    logo: Option<slam_ui::menu::LogoArt>,
    /// The menus' backgrounds blurred, up to two while one fades into another (ADR-0123).
    blurs: [BlurSlot<D>; 2],
    /// The last blur that failed, not tried again.
    blur_failed: Option<BlurKey>,
    glass_blurs: [BlurSlot<D>; 2],
    glass_blur_failed: Option<BlurKey>,
    /// The background blurred harder under the screen before play (ADR-0246).
    loader_blurs: [BlurSlot<D>; 2],
    loader_blur_failed: Option<BlurKey>,
}

/// A background blurred into a render target, and which image at which window size.
struct BlurSlot<D: Device> {
    blur: Blur<D>,
    image: Option<slam_render::upload::TextureHandle>,
    window: Extent,
    /// The blur's width the image was blurred with.
    radius: f32,
}

/// What a blur is of: the image, the window and the blur's width. One that failed is not
/// tried again until one of them changes.
type BlurKey = (slam_render::upload::TextureHandle, Extent, f32);

/// Texture ids the blurred backgrounds are drawn by: past any the registry hands out.
const BLUR_TEXTURES: [TextureId; 2] = [TextureId(u32::MAX - 1), TextureId(u32::MAX - 2)];
const GLASS_TEXTURES: [TextureId; 2] = [TextureId(u32::MAX - 3), TextureId(u32::MAX - 4)];
const LOADER_BLUR_TEXTURES: [TextureId; 2] = [TextureId(u32::MAX - 5), TextureId(u32::MAX - 6)];

fn blurred_region<D: Device>(
    region: AtlasRegion,
    image: slam_render::upload::TextureHandle,
    slots: &[BlurSlot<D>; 2],
    ids: [TextureId; 2],
    window: Extent,
    radius: f32,
) -> AtlasRegion {
    let slot = slots.iter().position(|slot| {
        radius > 0.0 && slot.image == Some(image) && slot.window == window && slot.radius == radius
    });
    slot.map_or(region, |slot| AtlasRegion {
        texture: ids[slot],
        uv: slam_render::atlas::UvRect::FULL,
        ..region
    })
}

fn toolbar_glass_height(
    theme: &Theme,
    toolbar: &slam_ui::toolbar::ToolbarFrame,
    height: f32,
    glass_mix: f32,
) -> u32 {
    if toolbar.visible && toolbar.slide > 0.0 && toolbar.transparency > 0.0 && glass_mix > 0.0 {
        let (away, _) = toolbar.slide_pose();
        (theme.toolbar_height * theme.scale(height) * (1.0 - away))
            .round()
            .clamp(0.0, height) as u32
    } else {
        0
    }
}

/// Writes what is around a scaled picture (ADR-0261) over a window of `window` pixels, in
/// units that make the window `units` big: black, and the beatmap's blurred background
/// over it when the settings ask. Allocation-free once `shapes` has room.
#[allow(clippy::too_many_arguments)]
fn push_around<D: Device>(
    shapes: &mut ShapeBatch,
    backgrounds: &mut Option<(TextureUploads, BackgroundFade)>,
    snapshot: &ShellSnapshot,
    r: &Resources<D>,
    window: Extent,
    units: Extent,
    radius: f32,
    now_ns: u64,
) {
    let (w, h) = (units.width as f32, units.height as f32);
    shapes.push_shape(&slam_render::shape::Shape::new(
        r.white.texture,
        r.white.uv,
        [0.0, 0.0],
        [w, h],
        Color::BLACK,
    ));
    if !snapshot.scaling.background {
        return;
    }
    let Some((uploads, fade)) = backgrounds else {
        return;
    };
    let from = shapes.len();
    let dim = fade.dim();
    fade.set_dim(snapshot.scaling.dim);
    let (width, height) = (window.width as f32, window.height as f32);
    fade.push(shapes, width, height, now_ns, 1.0, 1.0, |h| {
        match uploads.get(h) {
            TextureState::Ready(region) => Some(blurred_region(
                region,
                h,
                &r.loader_blurs,
                LOADER_BLUR_TEXTURES,
                units,
                radius,
            )),
            _ => None,
        }
    });
    fade.set_dim(dim);
    let map = Affine {
        a: w / width.max(1.0),
        d: h / height.max(1.0),
        ..Affine::IDENTITY
    };
    shapes.transform_from(from, &map, [1.0; 4]);
}

/// Blurs the background images `wanted` that are not blurred at the `window`'s size yet
/// (ADR-0123), at a quarter of the window, `blur` window pixels wide. Draws into render
/// targets only when an image or the size changes; then targets the window again.
#[allow(clippy::too_many_arguments)]
fn blur_backgrounds<D: Device>(
    device: &mut D,
    textures: &Textures<D::Texture>,
    slots: &mut [BlurSlot<D>; 2],
    failed: &mut Option<BlurKey>,
    uploads: &TextureUploads,
    wanted: [Option<slam_render::upload::TextureHandle>; 2],
    window: Extent,
    blur: f32,
) {
    let mut drew = false;
    let max_side = device.limits().max_texture_size;
    for image in wanted.into_iter().flatten() {
        if slots
            .iter()
            .any(|s| s.image == Some(image) && s.window == window && s.radius == blur)
            || *failed == Some((image, window, blur))
        {
            continue;
        }
        let TextureState::Ready(region) = uploads.get(image) else {
            continue;
        };
        let Some(texture) = textures.get(region.texture) else {
            continue;
        };
        // Its own slot at another size, or one showing nothing wanted.
        let index = slots
            .iter()
            .position(|s| s.image == Some(image))
            .or_else(|| {
                slots
                    .iter()
                    .position(|s| s.image.is_none_or(|old| !wanted.contains(&Some(old))))
            });
        let Some(slot) = index.and_then(|i| slots.get_mut(i)) else {
            continue;
        };
        let height = (window.height / 4).clamp(1, max_side);
        let scale = height as f32 / region.size.height.max(1) as f32;
        let width = ((region.size.width as f32 * scale).round() as u32).clamp(1, max_side);
        drew = true;
        slot.image = None;
        if slot
            .blur
            .run(
                device,
                texture,
                region.uv,
                Extent::new(width, height),
                blur / 4.0,
            )
            .is_ok()
        {
            slot.image = Some(image);
            slot.window = window;
            slot.radius = blur;
        } else {
            *failed = Some((image, window, blur));
        }
    }
    if drew {
        device.begin_pass(None, None);
    }
}

/// The draw thread's side. The device and its resources exist between `start` and `stop`.
struct View<B: render::Backend> {
    /// Saves the tour's screens (`crate::tour`).
    camera: Option<crate::tour::Camera>,
    /// Takes the frame a screenshot was asked for (ADR-0206).
    screenshots: Option<crate::screenshots::Grabber>,
    surface: Option<B>,
    resources: Option<Resources<B::Device>>,
    theme: Theme,
    glyphs: GlyphCache,
    menu: MenuView,
    song_select: SongSelectView,
    results: ResultsView,
    settings: SettingsView,
    /// Skin dropdowns for a new songs folder (ADR-0064).
    skin_views: Option<SkinViews>,
    /// Display and resolution dropdowns (ADR-0072).
    display_views: Option<ShownViews>,
    /// Output device dropdowns listed when the settings screen opens (ADR-0089).
    device_views: Option<DeviceViews>,
    shapes: ShapeBatch,
    text: SpriteBatch,
    /// The startup intro's view (ADR-0256). Kept after the intro: it is small, and freeing
    /// it would allocate in a frame.
    intro: IntroView,
    /// A snapshot with the intro has come: every start has one (ADR-0256).
    intro_seen: bool,
    /// Outlined glyphs, drawn last with the MSDF outline shader (ADR-0114).
    outlines: SpriteBatch,
    /// Set once a frame is shown: the intro starts then (ADR-0114).
    shown: Arc<AtomicBool>,
    /// Scenes of plays the update thread starts, and the one shown with its GPU resources.
    scenes: Option<rtrb::Consumer<(u64, PlayScene)>>,
    scene: Option<(u64, PlayScene, SceneGpu<B::Device>)>,
    /// The miss browser's previews the update thread passes on, and the one held
    /// (ADR-0249).
    previews: Option<rtrb::Consumer<MissPreview>>,
    preview: Option<HeldPreview<B::Device>>,
    preview_still: StillPicture<B::Device>,
    /// A shown play's new look (ADR-0202) loading behind `scene`, with when it came: it
    /// takes over once its images and glyphs are in, so the play never shows a scene
    /// without textures.
    incoming: Option<(u64, PlayScene, SceneGpu<B::Device>, u64)>,
    /// The look the new one took the place of, fading over it.
    leaving: Option<LeavingLook<B::Device>>,
    /// `scene` was on a layer: a snapshot without it now means it went (the scene arrives
    /// before the snapshot that shows it).
    scene_shown: bool,
    /// When `scene` came and, once its images and glyphs are in (or it waited
    /// [`SCENE_MAX_WAIT_NS`]), when it was first shown: until then it loads unseen, so a
    /// play never opens on the default skin (ADR-0246).
    scene_reveal: SceneReveal,
    /// Takes scenes no longer shown, to free them off this thread.
    scene_trash: Option<SceneTrash>,
    /// Read by the update thread for the layout.
    surface_size: Arc<AtomicU64>,
    /// The FPS counter over every screen (ADR-0060).
    fps: FpsOverlay,
    /// The volume overlay over every screen (ADR-0145).
    volume: VolumeView,
    /// The replay toast over every screen (ADR-0154).
    toast: slam_ui::toast::ToastView,
    /// The window of a skin change.
    skin_osd: slam_ui::skin_osd::SkinOsdView,
    /// The line of key hints.
    key_hints: slam_ui::key_hints::KeyHintsView,
    /// The menus' toolbar (ADR-0168).
    toolbar: slam_ui::toolbar::ToolbarView,
    /// The screen before play (ADR-0190).
    loader: slam_ui::player_loader::PlayerLoaderView,
    /// The skin builder (ADR-0193), its previews' textures and the profile row's dropdowns.
    builder: slam_ui::skin_builder::SkinBuilderView,
    /// The HUD layouts screen (ADR-0195) and the layout row's dropdowns.
    hud_layouts: slam_ui::hud_screen::HudScreenView,
    /// The HUD layout editor (ADR-0252).
    hud_editor: slam_ui::hud_editor::EditorView,
    /// The layouts' pictures (ADR-0252); `None` when their thread did not start.
    hud_pictures: Option<crate::hud_preview::Pictures<B::Device>>,
    layout_views: Option<crate::hud_layouts::worker::LayoutViews>,
    builder_textures: crate::skin_builder::BuilderTextures,
    profile_views: Option<crate::skin_builder::ProfileViews>,
    /// Views laid out in a language switched to (ADR-0091).
    languages: Option<LanguageViews>,
    /// Prepared interface views waiting for their matching layout generation.
    swap: LanguageSwap<Box<language::InterfaceViews>>,
    /// The language the views on show were laid out in (ADR-0210).
    shown_language: String,
    /// When the texts of a new language started fading in and for how long (ADR-0210).
    text_refresh: Option<(u64, u64)>,
    /// The menu's texture loader and the song select's background (ADR-0066).
    backgrounds: Option<(TextureUploads, BackgroundFade)>,
    /// Tells the update thread which snapshot was drawn (ADR-0127).
    thumb_shown: Option<crate::thumbnails::ThumbShown>,
    /// The menu cursor over everything (ADR-0124).
    menu_cursor: crate::menu_cursor::MenuCursorView,
    /// The skin's results screen images (ADR-0158).
    ranking: crate::ranking_skin::RankingView,
    /// The settings panel's skin preview strip (ADR-0210).
    skin_preview: crate::skin_preview::PreviewView,
    /// The pointer's smoothed place for the parallax (ADR-0132).
    parallax: crate::parallax::Parallax,
    _quit: crate::bench::QuitOnDrop,
}

/// Where the key hints go on the screen on top, and whether they are centred there: at the
/// bottom of the main menu between its tile of links and as far from the other edge, and in
/// the free part of the footer of the song select and of the results. `None` without a line.
fn hint_room(
    snapshot: &ShellSnapshot,
    theme: &Theme,
    width: f32,
    height: f32,
) -> Option<(slam_ui::menu::Rect, bool)> {
    use slam_ui::key_hints::HintContext;
    let context = snapshot.hints.context?;
    let top = &snapshot.layers.iter().flatten().last()?.view;
    match (context, top) {
        (HintContext::MenuClosed { .. } | HintContext::MenuOpen, ScreenView::Menu(menu)) => {
            let layout = slam_ui::menu::MenuLayout::new(width, height, theme);
            Some((layout.hint_room(menu.links.is_some()), true))
        }
        (HintContext::SongSelect | HintContext::SongSearch, ScreenView::SongSelect(screen)) => {
            Some((screen.footer_room(width, height, theme), false))
        }
        (HintContext::Results | HintContext::ResultsMisses, ScreenView::Results(_))
            if !snapshot.ranking.stable() =>
        {
            let board = slam_ui::results::board::BoardLayout::new(width, height, theme);
            Some((board.bar_room(), false))
        }
        _ => None,
    }
}

/// Whether a layer of `snapshot` shows the play `id`.
fn scene_on_layers(snapshot: &ShellSnapshot, id: u64) -> bool {
    snapshot
        .layers
        .iter()
        .flatten()
        .any(|layer| matches!(layer.view, ScreenView::Play(shown) if shown == id))
}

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

/// When the play's scene came and when it was first shown (ADR-0246).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SceneReveal {
    arrived_ns: u64,
    shown_ns: Option<u64>,
}

impl SceneReveal {
    fn arrived(now_ns: u64) -> Self {
        Self {
            arrived_ns: now_ns,
            shown_ns: None,
        }
    }

    /// Shows the scene once `loaded`, or once it waited [`SCENE_MAX_WAIT_NS`].
    fn settle(&mut self, loaded: bool, now_ns: u64) {
        if self.shown_ns.is_none()
            && (loaded || now_ns.saturating_sub(self.arrived_ns) >= SCENE_MAX_WAIT_NS)
        {
            self.shown_ns = Some(now_ns);
        }
    }

    /// The scene's and the HUD's opacity at `now_ns`: `None` while it loads unseen.
    fn alphas(&self, now_ns: u64) -> Option<(f32, f32)> {
        let since = now_ns.saturating_sub(self.shown_ns?);
        let ramp = |length: u64| {
            let t = (since as f64 / length as f64).clamp(0.0, 1.0) as f32;
            t * t * (3.0 - 2.0 * t)
        };
        Some((ramp(SCENE_REVEAL_NS), ramp(HUD_REVEAL_NS)))
    }
}

/// How long a play's old look fades over its new one.
const LOOK_FADE_NS: u64 = 280_000_000;
/// The picture of the old look, for the renderer.
const LOOK_TEXTURE: TextureId = TextureId(u32::MAX - 10);

/// A play's look that a new one took the place of: it goes on being drawn, into a picture
/// that fades over the new look, and is then freed.
struct LeavingLook<D: Device> {
    id: u64,
    scene: PlayScene,
    gpu: SceneGpu<D>,
    target: D::RenderTarget,
    size: Extent,
    since_ns: u64,
}

impl<D: Device> LeavingLook<D> {
    /// How opaque it still is at `now_ns`; 0 once it is gone.
    fn alpha(&self, now_ns: u64, theme: &Theme) -> f32 {
        let length = theme.transition_ns(LOOK_FADE_NS);
        if length == 0 {
            return 0.0;
        }
        let t = slam_ui::anim::progress(self.since_ns, now_ns, length);
        1.0 - slam_ui::anim::ease_in_out_cubic(t)
    }
}

/// Destroys the leaving look's GPU resources and hands its scene to the loader.
fn retire_look<D: Device>(
    look: &mut Option<LeavingLook<D>>,
    trash: &mut Option<SceneTrash>,
    device: &mut D,
) {
    if let Some(look) = look.take() {
        device.destroy_render_target(look.target);
        retire(&mut Some((look.id, look.scene, look.gpu)), trash, device);
    }
}

/// Frees the new look still loading, if any, as [`retire`].
fn retire_incoming<D: Device>(
    incoming: &mut Option<(u64, PlayScene, SceneGpu<D>, u64)>,
    trash: &mut Option<SceneTrash>,
    device: &mut D,
) {
    let mut scene = incoming.take().map(|(id, scene, gpu, _)| (id, scene, gpu));
    retire(&mut scene, trash, device);
}

/// Destroys `scene`'s GPU resources and hands it to the loader. Navigation.
fn retire<D: Device>(
    scene: &mut Option<(u64, PlayScene, SceneGpu<D>)>,
    trash: &mut Option<SceneTrash>,
    device: &mut D,
) {
    if let Some((_, old, gpu)) = scene.take() {
        gpu.destroy(device);
        if let Some(trash) = trash {
            trash.free(old);
        }
    }
}

/// The miss preview the draw thread holds (ADR-0249): its scene with its GPU resources,
/// the window's snapshots, the picture it draws into and the snapshot it draws.
struct HeldPreview<D: Device> {
    id: u64,
    scene: PlayScene,
    gpu: SceneGpu<D>,
    frames: crate::miss_preview::PreviewFrames,
    target: Option<(D::RenderTarget, Extent)>,
    snapshot: Box<slam_play::PlaySnapshot>,
    /// When it came, and whether its images are in: until then (or
    /// [`SCENE_MAX_WAIT_NS`]) the picture stays empty, as a play's scene loads unseen.
    arrived_ns: u64,
    loaded: bool,
    /// A snapshot has shown it: from then on a snapshot without it means it went. Until
    /// then the snapshot that shows it may still be on its way (it comes a tick after).
    shown: bool,
    /// Where it was drawn last (ms from the miss) and how often it went back: each time
    /// counts as a restart, so the cursor's trail starts over (ADR-0249).
    last_at: f64,
    rewinds: u32,
    /// A frame was drawn into `target`: the picture is this preview's from then on, the
    /// last one's until then.
    drawn: bool,
}

/// The last preview's picture, kept while the next one is made (ADR-0249).
type StillPicture<D> = Option<(<D as Device>::RenderTarget, Extent)>;

/// Destroys the held preview's GPU resources and hands its scene and snapshots to the
/// loader. Navigation. A drawn picture goes to `still` (whose old one goes) when `keep`.
fn retire_preview<D: Device>(
    preview: &mut Option<HeldPreview<D>>,
    still: &mut StillPicture<D>,
    keep: bool,
    trash: &mut Option<SceneTrash>,
    device: &mut D,
) {
    if let Some(held) = preview.take() {
        held.gpu.destroy(device);
        if let Some((target, extent)) = held.target {
            if keep && held.drawn {
                if let Some((old, _)) = still.replace((target, extent)) {
                    device.destroy_render_target(old);
                }
            } else {
                device.destroy_render_target(target);
            }
        }
        if let Some(trash) = trash {
            trash.free(held.scene);
            trash.free_frames(held.frames);
        }
    }
}

/// Whether the results on a layer of `snapshot` have their miss browser open.
fn browser_open(snapshot: &ShellSnapshot) -> bool {
    snapshot.layers.iter().flatten().any(
        |layer| matches!(&layer.view, ScreenView::Results(results) if results.browser.is_some()),
    )
}

/// The miss preview the results on a layer of `snapshot` show, where it is at `now_ns`
/// (ms from the miss) and how close (ADR-0249).
fn shown_preview(
    snapshot: &ShellSnapshot,
    now_ns: u64,
) -> Option<(u64, f64, slam_ui::results::preview::Zoom)> {
    snapshot
        .layers
        .iter()
        .flatten()
        .find_map(|layer| match &layer.view {
            ScreenView::Results(results) => {
                let browser = results.browser.as_ref()?;
                Some((
                    browser.source.ready()?,
                    browser.preview_at(now_ns)?,
                    browser.zoom,
                ))
            }
            _ => None,
        })
}

impl<B: render::Backend> Draw<ShellSnapshot> for View<B> {
    fn start(&mut self) {
        // The window thread made the surface and a device on it (ADR-0018, ADR-0080);
        // failing now is a driver fault the shell does not recover from.
        let surface = self.surface.take().expect("surface is set before start");
        let mut device = surface.create_device().expect("render device");
        crate::feedback::set_driver(format!("{}, {}", B::NAME, B::driver_info(&device)));
        let renderer = SpriteRenderer::with_layout(
            &mut device,
            DEFAULT_SLOTS,
            &shaders::UI_SHAPE,
            SHAPE_LAYOUT,
        )
        .expect("renderer");
        let text_renderer = SpriteRenderer::with_shader(&mut device, DEFAULT_SLOTS, &shaders::MSDF)
            .expect("text renderer");
        let outline_renderer =
            SpriteRenderer::with_shader(&mut device, DEFAULT_SLOTS, &shaders::MSDF_OUTLINE)
                .expect("outline renderer");
        let mut textures = Textures::with_capacity(MAX_TEXTURES);
        let mut atlas = Atlas::new(Extent::new(64, 64), TextureFormat::Rgba8);
        let white = atlas
            .add(
                &mut device,
                &mut textures,
                Extent::new(8, 8),
                &[255; 8 * 8 * 4],
            )
            .expect("white square");
        let logo = crate::logo_art::upload(&mut device, &mut textures).map(|(_, art)| art);
        // Glyphs are made before the first frame: a glyph takes several frames to appear.
        let deadline = Instant::now() + GLYPH_WARM_TIMEOUT;
        while self.request_glyphs() > 0 && Instant::now() < deadline {
            self.glyphs.process(&mut device, &mut textures);
            std::thread::sleep(Duration::from_millis(1));
        }
        let blur_slot = |device: &mut B::Device| BlurSlot {
            blur: Blur::new(device).expect("blur"),
            image: None,
            window: Extent::new(0, 0),
            radius: 0.0,
        };
        let blurs = [blur_slot(&mut device), blur_slot(&mut device)];
        let glass_blurs = [blur_slot(&mut device), blur_slot(&mut device)];
        let loader_blurs = [blur_slot(&mut device), blur_slot(&mut device)];
        self.resources = Some(Resources {
            device,
            textures,
            renderer,
            text_renderer,
            outline_renderer,
            white,
            logo,
            blurs,
            blur_failed: None,
            glass_blurs,
            glass_blur_failed: None,
            loader_blurs,
            loader_blur_failed: None,
        });
    }

    fn frame(&mut self, info: &FrameInfo, snapshot: &ShellSnapshot) {
        let r = self.resources.as_mut().expect("started");
        let mut layer_views = snapshot.layers.iter().flatten().map(|layer| &layer.view);
        let gameplay = layer_views
            .clone()
            .next_back()
            .is_some_and(|view| matches!(view, ScreenView::Play(_)));
        // Black with a play on any layer, as lazer's renderer clears: a fully dimmed
        // background is not drawn (`BackgroundView::push`) and shows as this.
        let clear = if layer_views.any(|view| matches!(view, ScreenView::Play(_))) {
            Color::BLACK
        } else {
            self.theme.background
        };
        // Until the update thread's first snapshot there is nothing to show, and it must not
        // cover the desktop (ADR-0256).
        self.intro_seen |= snapshot.intro.is_some();
        if !self.intro_seen {
            return;
        }
        // Before the frame: it may go to another surface (ADR-0256).
        let opaque = snapshot.intro.is_none_or(|intro| intro.is_opaque());
        let over_desktop = B::cover(&mut r.device, opaque, info.wait.woke_ns) && !opaque;
        r.device.set_surface_area(None);
        let window = r.device.begin_frame(clear);
        // Everything goes into its area of the window (ADR-0261).
        let everything = snapshot
            .scaling
            .area(crate::settings::ScalingMode::Everything, window);
        let scaled_play = snapshot
            .scaling
            .area(crate::settings::ScalingMode::Gameplay, window);
        let size = everything.map_or(window, |area| Extent::new(area.width, area.height));
        r.device.set_surface_area(everything);
        self.menu_cursor
            .set_origin(everything.map_or([0.0; 2], |area| [area.x as f32, area.y as f32]));
        if let Some(scenes) = &mut self.scenes
            && let Ok((id, mut scene)) = scenes.pop()
        {
            // A play's new look (ADR-0096) is shown as its old scene was: if the play has
            // gone meanwhile, it goes at once instead of waiting for the next play.
            let shown = self.scene_shown && self.scene.as_ref().is_some_and(|(old, ..)| *old == id);
            // The glyphs come in over the first frames; the lead-in runs meanwhile.
            let gpu = scene.start(&mut r.device, Duration::ZERO, None);
            if shown {
                // The shown play's new look loads behind the old one (ADR-0202); a newer
                // one replaces one still loading.
                retire_incoming(&mut self.incoming, &mut self.scene_trash, &mut r.device);
                self.incoming = Some((id, scene, gpu, info.wait.woke_ns));
            } else {
                retire_incoming(&mut self.incoming, &mut self.scene_trash, &mut r.device);
                retire(&mut self.scene, &mut self.scene_trash, &mut r.device);
                self.scene = Some((id, scene, gpu));
                self.scene_shown = false;
                self.scene_reveal = SceneReveal::arrived(info.wait.woke_ns);
            }
        }
        if let Some((_, scene, gpu)) = &mut self.scene
            && self.scene_reveal.shown_ns.is_none()
        {
            scene.load(gpu, &mut r.device);
            self.scene_reveal.settle(scene.loaded(), info.wait.woke_ns);
        }
        // How big the play shows: its pictures are as big.
        let play_size = scaled_play.map_or(size, |area| Extent::new(area.width, area.height));
        if let Some((id, scene, gpu, since)) = &mut self.incoming {
            scene.load(gpu, &mut r.device);
            let current = self.scene.as_ref().is_some_and(|(old, ..)| old == id);
            let waited = info.wait.woke_ns.saturating_sub(*since) >= INCOMING_MAX_WAIT_NS;
            if !current {
                // The play went while its new look loaded: it goes too, now.
                retire_incoming(&mut self.incoming, &mut self.scene_trash, &mut r.device);
            } else if scene.loaded() || waited {
                // The old look fades over the new one while the play goes on; without a
                // picture to draw it into (or with the animations off) it goes at once.
                retire_look(&mut self.leaving, &mut self.scene_trash, &mut r.device);
                if self.theme.transition_ns(LOOK_FADE_NS) > 0
                    && snapshot.play_exit <= 0.0
                    && !play_size.is_empty()
                    && let Ok(target) =
                        r.device
                            .create_render_target(&slam_render::RenderTargetDesc {
                                size: play_size,
                                format: TextureFormat::Rgba8,
                            })
                    && let Some((id, scene, gpu)) = self.scene.take()
                {
                    self.leaving = Some(LeavingLook {
                        id,
                        scene,
                        gpu,
                        target,
                        size: play_size,
                        since_ns: info.wait.woke_ns,
                    });
                }
                retire(&mut self.scene, &mut self.scene_trash, &mut r.device);
                self.scene = self
                    .incoming
                    .take()
                    .map(|(id, scene, gpu, _)| (id, scene, gpu));
                // `scene_shown` stays: the play is shown, now with its new look.
            }
        }
        if let Some((id, _, _)) = &self.scene {
            match (scene_on_layers(snapshot, *id), self.scene_shown) {
                (true, _) => self.scene_shown = true,
                (false, true) => {
                    retire(&mut self.scene, &mut self.scene_trash, &mut r.device);
                    self.scene_shown = false;
                }
                (false, false) => {}
            }
        }
        if let Some(look) = &mut self.leaving {
            // The player leaving has the play's own way out, which the still menu of the
            // old look would cover.
            let gone = look.alpha(info.wait.woke_ns, &self.theme) <= 0.0
                || snapshot.play_exit > 0.0
                || look.size != play_size
                || !scene_on_layers(snapshot, look.id);
            if gone {
                retire_look(&mut self.leaving, &mut self.scene_trash, &mut r.device);
            } else {
                look.scene.draw_into(
                    &mut look.gpu,
                    &mut r.device,
                    &look.target,
                    play_size,
                    info.wait.woke_ns,
                    &snapshot.play,
                );
            }
        }
        if let Some(previews) = &mut self.previews
            && let Ok(MissPreview {
                id,
                mut scene,
                frames,
            }) = previews.pop()
        {
            retire_preview(
                &mut self.preview,
                &mut self.preview_still,
                true,
                &mut self.scene_trash,
                &mut r.device,
            );
            let gpu = scene.start(&mut r.device, Duration::ZERO, None);
            self.preview = Some(HeldPreview {
                id,
                scene,
                gpu,
                frames,
                target: None,
                snapshot: Box::default(),
                arrived_ns: info.wait.woke_ns,
                loaded: false,
                shown: false,
                last_at: f64::NEG_INFINITY,
                rewinds: 0,
                drawn: false,
            });
        }
        let shown = shown_preview(snapshot, info.wait.woke_ns);
        if let Some(held) = &mut self.preview {
            let on_show = shown.is_some_and(|(id, ..)| id == held.id);
            held.shown |= on_show;
            // Another preview shows, or this one showed and went, or it never came to show.
            let other = shown.is_some_and(|(id, ..)| id != held.id);
            let gone = held.shown && !on_show;
            let unwanted = !held.shown
                && info.wait.woke_ns.saturating_sub(held.arrived_ns) >= 2 * SCENE_MAX_WAIT_NS;
            if other || gone || unwanted {
                retire_preview(
                    &mut self.preview,
                    &mut self.preview_still,
                    true,
                    &mut self.scene_trash,
                    &mut r.device,
                );
            }
        }
        // The browser closed: the last picture is not wanted any more.
        if !browser_open(snapshot)
            && let Some((still, _)) = self.preview_still.take()
        {
            r.device.destroy_render_target(still);
        }
        if let (Some(held), Some((id, at, zoom))) = (&mut self.preview, shown)
            && held.id == id
        {
            let field = self
                .results
                .preview_frame(size.width as f32, size.height as f32);
            let want = Extent::new(
                field.width.round().max(0.0) as u32,
                field.height.round().max(0.0) as u32,
            );
            if held.target.as_ref().is_none_or(|(_, has)| *has != want) {
                if let Some((target, _)) = held.target.take() {
                    r.device.destroy_render_target(target);
                }
                if !want.is_empty()
                    && let Ok(target) =
                        r.device
                            .create_render_target(&slam_render::RenderTargetDesc {
                                size: want,
                                format: TextureFormat::Rgba8,
                            })
                {
                    held.target = Some((target, want));
                }
            }
            if !held.loaded {
                held.scene.load(&mut held.gpu, &mut r.device);
                held.loaded = held.scene.loaded()
                    || info.wait.woke_ns.saturating_sub(held.arrived_ns) >= SCENE_MAX_WAIT_NS;
            }
            let background = Color::rgb(0.047, 0.035, 0.063);
            if let Some((target, _)) = &held.target
                && !held.loaded
            {
                r.device.begin_pass(Some(target), Some(background));
                r.device.begin_pass(None, None);
            } else if let Some((target, extent)) = &held.target
                && let Some(now_ns) = held.frames.write(at, &mut held.snapshot)
            {
                if at < held.last_at {
                    held.rewinds = held.rewinds.wrapping_add(1);
                }
                held.last_at = at;
                held.snapshot.restarts = held.snapshot.restarts.wrapping_add(held.rewinds);
                let (origin, scale) = zoom.fit(extent.width as f32, extent.height as f32);
                held.scene.draw_preview(
                    &mut held.gpu,
                    &mut r.device,
                    target,
                    *extent,
                    origin,
                    scale,
                    now_ns,
                    &held.snapshot,
                    background,
                );
                held.drawn = true;
            }
        }
        if let Some(pictures) = &mut self.hud_pictures {
            let (width, height) = (size.width as f32, size.height as f32);
            let whole = |[w, h]: [f32; 2]| {
                Extent::new(w.round().max(0.0) as u32, h.round().max(0.0) as u32)
            };
            let views = || snapshot.layers.iter().flatten().map(|layer| &layer.view);
            let frame = views().find_map(|view| match view {
                ScreenView::HudLayouts(frame) => Some(frame),
                _ => None,
            });
            // The editor's canvas goes before the picture of the layouts screen under it.
            let edited = views().find_map(|view| match view {
                ScreenView::HudEditor { places, at_ms, .. } => Some((places.as_deref(), *at_ms)),
                _ => None,
            });
            let canvas = self.hud_editor.canvas().or(self.hud_layouts.picture_rect());
            let edited = edited.map(|(places, at_ms)| crate::hud_preview::Wanted {
                selected: crate::hud_preview::ONLY,
                instead: frame.map_or(0, |frame| frame.selected()),
                at_ms,
                music: snapshot.preview_music,
                component: self
                    .hud_editor
                    .component()
                    .map(|(size, behind)| (whole(size), behind)),
                places,
                picture: whole(canvas.map_or([0.0; 2], |r| [r.width, r.height])),
                thumb: Extent::new(0, 0),
            });
            let wanted = frame.map(|frame| {
                let picture = self.hud_layouts.picture_rect();
                crate::hud_preview::Wanted {
                    selected: frame.selected(),
                    instead: 0,
                    at_ms: None,
                    music: snapshot.preview_music,
                    component: None,
                    places: None,
                    picture: whole(picture.map_or([0.0; 2], |r| [r.width, r.height])),
                    thumb: whole(slam_ui::hud_screen::thumb_size(width, height, &self.theme)),
                }
            });
            let built = views().find_map(|view| match view {
                ScreenView::SkinBuilder { frame, .. } => Some(frame),
                _ => None,
            });
            let built = built.map(|frame| {
                let picture = slam_ui::skin_builder::SkinBuilderView::picture_rect(
                    width,
                    height,
                    &self.theme,
                );
                let whole_skin = frame.mode == slam_ui::skin_builder::PreviewMode::Whole;
                crate::hud_preview::Wanted {
                    selected: usize::from(whole_skin),
                    instead: 0,
                    at_ms: None,
                    music: snapshot.preview_music,
                    component: None,
                    places: None,
                    picture: whole([picture.width, picture.height]),
                    thumb: Extent::new(16, 9),
                }
            });
            let wanted = edited.or(wanted).or(built);
            pictures.frame(&mut r.device, wanted, info.wait.woke_ns);
        }
        self.surface_size
            .store(pack_size(window.width, window.height), Ordering::Relaxed);
        if let Some(views) = &mut self.skin_views
            && let Some(mut view) = views.take()
        {
            // Its glyphs are requested as it is drawn, like every text's.
            self.settings.swap_dropdown(rows::skin_row(), &mut view);
            views.give_back(view);
        }
        if let Some(views) = &mut self.device_views
            && let Some(mut view) = views.take()
        {
            self.settings.swap_dropdown(rows::device_row(), &mut view);
            views.give_back(view);
        }
        if let Some(views) = &mut self.display_views {
            views.receive();
        }
        let arrived = self.languages.as_mut().and_then(LanguageViews::take);
        if let Some(older) = self.swap.receive(snapshot.language_switch, arrived)
            && let Some(languages) = &mut self.languages
        {
            languages.give_back(older);
        }
        if let Some(mut views) = self.swap.take(|views| {
            glyphs_pending(
                &mut self.glyphs,
                &views.menu,
                &views.song_select,
                &views.results,
                &views.settings,
                |glyphs| views.fps.request_glyphs(glyphs),
                &views.volume,
                &views.toast,
                &views.toolbar,
            ) == 0
        }) && let Some(languages) = &mut self.languages
        {
            language::carry_dropdowns(
                &mut self.settings,
                &mut views.settings,
                &[rows::skin_row(), rows::device_row()],
            );
            if let Some(shown) = &mut self.display_views {
                shown.move_screen(&mut self.settings, &mut views.settings);
            }
            std::mem::swap(&mut self.menu, &mut views.menu);
            views.song_select.carry_motion(&mut self.song_select);
            std::mem::swap(&mut self.song_select, &mut views.song_select);
            std::mem::swap(&mut self.results, &mut views.results);
            views.settings.carry_motion(&mut self.settings);
            views.volume.carry_motion(&self.volume);
            views.toolbar.carry_motion(&self.toolbar);
            std::mem::swap(&mut self.settings, &mut views.settings);
            self.fps.swap_view(&mut views.fps);
            std::mem::swap(&mut self.volume, &mut views.volume);
            std::mem::swap(&mut self.toast, &mut views.toast);
            std::mem::swap(&mut self.skin_osd, &mut views.skin_osd);
            std::mem::swap(&mut self.key_hints, &mut views.key_hints);
            std::mem::swap(&mut self.toolbar, &mut views.toolbar);
            std::mem::swap(&mut self.loader, &mut views.loader);
            std::mem::swap(&mut self.builder, &mut views.builder);
            std::mem::swap(&mut self.hud_layouts, &mut views.hud_layouts);
            std::mem::swap(&mut self.hud_editor, &mut views.hud_editor);
            self.theme = views.theme;
            if views.language != self.shown_language {
                // Instead of the curtain, the texts fade in again in the new language
                // (ADR-0210). Swapped rather than copied: no allocation here.
                std::mem::swap(&mut self.shown_language, &mut views.language);
                let length = self.theme.transition_ns(Theme::ns(TEXT_REFRESH_MS));
                self.text_refresh = (length > 0).then_some((info.wait.woke_ns, length));
            }
            languages.give_back(views);
        }
        // After a swap too: views made for an older scale catch up here.
        // Each view lays its texts out again at its next push, as after a resize (ADR-0230);
        // 0 is a slot no tick has filled yet.
        if snapshot.ui_scale > 0.0 && self.theme.set_ui_scale(snapshot.ui_scale) {
            let ui_scale = self.theme.ui_scale;
            self.menu.set_ui_scale(ui_scale);
            self.song_select.set_ui_scale(ui_scale);
            self.results.set_ui_scale(ui_scale);
            self.settings.set_ui_scale(ui_scale);
            self.volume.set_ui_scale(ui_scale);
            self.toast.set_ui_scale(ui_scale);
            self.skin_osd.set_ui_scale(ui_scale);
            self.key_hints.set_ui_scale(ui_scale);
            self.toolbar.set_ui_scale(ui_scale);
            self.loader.set_ui_scale(ui_scale);
            self.builder.set_ui_scale(ui_scale);
            self.hud_layouts.set_ui_scale(ui_scale);
            self.hud_editor.set_ui_scale(ui_scale);
        }
        self.glyphs.process(&mut r.device, &mut r.textures);
        self.menu_cursor.process(&mut r.device, &mut r.textures);
        self.ranking.process(&mut r.device, &mut r.textures);
        self.ranking.acknowledge(snapshot.ranking_seq);
        self.skin_preview.process(&mut r.device, &mut r.textures);
        self.skin_preview.advance(
            info.wait.woke_ns,
            snapshot.skin_preview_seq,
            snapshot.skin_preview,
            &self.theme,
        );
        self.builder_textures
            .process(&mut r.device, &mut r.textures);
        if let Some(views) = &mut self.profile_views
            && let Some(mut view) = views.take()
        {
            self.settings.swap_dropdown(rows::profile_row(), &mut view);
            views.give_back(view);
        }
        if let Some(views) = &mut self.layout_views
            && let Some(mut view) = views.take()
        {
            self.settings.swap_dropdown(rows::layout_row(), &mut view);
            views.give_back(view);
        }
        // On every screen: releases queued during a play would otherwise fill the queue.
        if let Some(shown) = &self.thumb_shown {
            shown.set(snapshot.thumbnails.seq);
        }
        let glass_mix = self.toolbar.glass_mix(info.wait.woke_ns);
        let glass_height = toolbar_glass_height(
            &self.theme,
            &snapshot.toolbar,
            size.height as f32,
            glass_mix,
        );
        let scale = self.theme.scale(size.height as f32);
        let blur_radius = self.theme.background_blur
            * scale
            * if snapshot.notifications.is_some() {
                1.5
            } else {
                1.0
            };
        let glass_radius = self.theme.toolbar_blur_radius * snapshot.toolbar.blur * scale;
        let glass_separate = glass_height > 0 && glass_radius != blur_radius;
        // The screen before play blurs the background harder (`loader.png`, ADR-0246).
        let loader_radius = self.theme.loader_blur * scale;
        let loader_shown = snapshot
            .layers
            .iter()
            .flatten()
            .any(|layer| matches!(layer.view, ScreenView::Loader(_)));
        if let Some((uploads, fade)) = &mut self.backgrounds {
            uploads.process(&mut r.device, &mut r.textures);
            fade.set_dim(snapshot.background_dim);
            fade.set_instant(snapshot.intro.is_some_and(|intro| intro.elapsed_ns == 0));
            fade.advance(snapshot.background, info.wait.woke_ns, |h| uploads.get(h));
            // Only where a background shows, and not in a minimised window.
            let shows_background = snapshot
                .layers
                .iter()
                .flatten()
                .any(|layer| match layer.view {
                    ScreenView::Menu(_) => snapshot.menu_background,
                    ScreenView::SongSelect(_) | ScreenView::Loader(_) => true,
                    _ => false,
                });
            let around = (everything.is_some() || scaled_play.is_some())
                && snapshot.scaling.background
                && loader_radius > 0.0;
            if (shows_background || around) && size.width > 0 && size.height > 0 {
                let visible = fade.visible(info.wait.woke_ns);
                if blur_radius > 0.0 {
                    blur_backgrounds(
                        &mut r.device,
                        &r.textures,
                        &mut r.blurs,
                        &mut r.blur_failed,
                        uploads,
                        visible,
                        size,
                        blur_radius,
                    );
                }
                if (loader_shown || around) && loader_radius > 0.0 {
                    blur_backgrounds(
                        &mut r.device,
                        &r.textures,
                        &mut r.loader_blurs,
                        &mut r.loader_blur_failed,
                        uploads,
                        visible,
                        size,
                        loader_radius,
                    );
                }
                if glass_separate && glass_radius > 0.0 {
                    blur_backgrounds(
                        &mut r.device,
                        &r.textures,
                        &mut r.glass_blurs,
                        &mut r.glass_blur_failed,
                        uploads,
                        visible,
                        size,
                        glass_radius,
                    );
                }
            }
        }
        let effects = self.theme.effects;
        let in_place = |region, image| {
            blurred_region(region, image, &r.blurs, BLUR_TEXTURES, size, blur_radius)
        };
        // The main menu's background drifts in and back out (ADR-0123).
        let zoom = if effects {
            let t =
                info.wait.woke_ns as f64 / 1e9 / f64::from(self.theme.background_motion_seconds);
            1.0 + self.theme.background_motion
                * 0.5
                * (1.0 - (t * std::f64::consts::TAU).cos()) as f32
        } else {
            1.0
        };
        let (width, height) = (size.width as f32, size.height as f32);
        self.fps
            .frame(info.wait.woke_ns, width, height, snapshot.fps, gameplay);
        self.shapes.clear();
        self.text.clear();
        self.outlines.clear();
        // What is around everything, under it: black or the background, for the whole window.
        // Not while the intro is over the desktop: that is around it then (ADR-0256).
        if everything.is_some() && !over_desktop {
            push_around(
                &mut self.shapes,
                &mut self.backgrounds,
                snapshot,
                r,
                window,
                size,
                loader_radius,
                info.wait.woke_ns,
            );
        }
        let around_end = self.shapes.len() as u32;
        // Where the play is on the window, and how big.
        let play_place = scaled_play.map_or(([0.0; 2], [width, height]), |area| {
            (
                [area.x as f32, area.y as f32],
                [area.width as f32, area.height as f32],
            )
        });
        // Where the shapes around a scaled play end.
        let mut play_around: Option<u32> = None;
        // The menus' parallax: the pointer's smoothed place and the shifts it makes
        // (ADR-0132). Not in a play, a pause or the results.
        let pointer = self.parallax.update(
            info.wait.woke_ns,
            [width, height],
            self.theme.parallax_half_life,
        );
        let strength = snapshot.parallax;
        // The background follows the screens aside under the settings panel (ADR-0180).
        let background_map = crate::parallax::aside_map(snapshot.aside * width, [width, height])
            .then_after(&crate::parallax::layer_map(
                pointer,
                [width, height],
                self.theme.parallax_background,
                strength,
                true,
            ));
        let menu_map = crate::parallax::layer_map(
            pointer,
            [width, height],
            self.theme.parallax_menu,
            strength,
            false,
        );
        // The sheens sweep and the glows pulse with the frame's time (ADR-0123), wrapped in
        // f64 before it narrows to f32.
        let cycles = (info.wait.woke_ns as f64 / 1e9 * f64::from(self.theme.effect_speed))
            .rem_euclid(1024.0);
        self.shapes.set_drift(cycles as f32);
        self.menu.set_logo_hidden(
            snapshot.intro.is_some_and(|i| i.hides_menu_logo()) || snapshot.logo_flight.is_some(),
        );
        // Where each layer's sprites end: layers are drawn one after another, shapes then
        // text, so a screen coming in covers the text of the one leaving.
        // The song list's thumbnails that are uploaded (ADR-0127).
        let mut thumb_rows: [Option<RowThumb>; MAX_VISIBLE_ROWS] = [None; MAX_VISIBLE_ROWS];
        if let Some((uploads, _)) = &self.backgrounds {
            for (slot, handle) in thumb_rows.iter_mut().zip(snapshot.thumbnails.handles) {
                if let Some(handle) = handle
                    && let TextureState::Ready(region) = uploads.get(handle)
                {
                    *slot = Some(RowThumb { handle, region });
                }
            }
        }
        // The screens' layers and the settings panel's.
        // Six a screen, the flying logo, the toolbar's two, the notification centre and the
        // settings panel's.
        const DRAW_LAYERS: usize =
            6 * MAX_LAYERS + 1 + 2 + 2 + crate::panel_layers::PANEL_LAYER_COUNT;
        let mut ends = [(0_u32, 0_u32, false); DRAW_LAYERS];
        let mut clips: [Option<ScissorRect>; DRAW_LAYERS] = [None; DRAW_LAYERS];
        let mut layers = 0;
        // Between the menu and the song select they show one background: the menu's layer
        // draws it once while it settles from the menu's drift to the song select's rest, the
        // song select's layer leaves its own out (ADR-0236).
        let shared = snapshot
            .menu_background
            .then(|| {
                menu_song_progress(snapshot.layers.iter().flatten().map(|layer| {
                    (
                        matches!(layer.view, ScreenView::Menu(_)),
                        matches!(layer.view, ScreenView::SongSelect(_)),
                        layer.pose.stage,
                    )
                }))
            })
            .flatten();
        let exit_hold = snapshot
            .layers
            .iter()
            .flatten()
            .find_map(|layer| match &layer.view {
                ScreenView::Menu(menu) if menu.exit_hold.is_some() => Some(menu),
                _ => None,
            });
        let over_play_exit = snapshot.play_exit > 0.0
            || snapshot
                .layers
                .iter()
                .flatten()
                .any(|layer| matches!(layer.view, ScreenView::Play(_)));
        for layer in snapshot.layers.iter().flatten() {
            // Where the screen's own quads start: its background is not scaled.
            let mut layer_from = (self.shapes.len(), self.text.len());
            let background_zoom = match (&layer.view, shared) {
                (ScreenView::Menu(_), Some(p)) => {
                    Some(zoom + (1.0 - zoom) * slam_ui::anim::ease_out_cubic(p))
                }
                (ScreenView::Menu(_), None) if snapshot.menu_background => Some(zoom),
                (ScreenView::SongSelect(_), Some(_)) => None,
                (ScreenView::SongSelect(_), None) => Some(1.0),
                _ => None,
            };
            // A storyboard keeps each screen's background out of the other's way (ADR-0236),
            // unless the two share it.
            let stage_background = if shared.is_some() {
                1.0
            } else if matches!(layer.view, ScreenView::SongSelect(_)) && over_play_exit {
                // Back from a play that went to black: out of its black (ADR-0249). Back
                // from the results it keeps the background they shared.
                slam_ui::choreography::background_fade(layer.pose.stage)
                    * slam_ui::choreography::song_select_back_background(layer.pose.stage)
            } else {
                slam_ui::choreography::background_fade(layer.pose.stage)
            };
            if let (Some(zoom), Some((uploads, fade))) = (background_zoom, &self.backgrounds) {
                let mut push_background = |glass, opacity| {
                    let from = self.shapes.len();
                    fade.push(
                        &mut self.shapes,
                        width,
                        height,
                        info.wait.woke_ns,
                        layer.pose.opacity * opacity * stage_background,
                        zoom,
                        |h| {
                            let TextureState::Ready(region) = uploads.get(h) else {
                                return None;
                            };
                            Some(if glass {
                                blurred_region(
                                    region,
                                    h,
                                    &r.glass_blurs,
                                    GLASS_TEXTURES,
                                    size,
                                    glass_radius,
                                )
                            } else {
                                in_place(region, h)
                            })
                        },
                    );
                    self.shapes.transform_from(from, &background_map, [1.0; 4]);
                    (self.shapes.len() as u32, self.text.len() as u32, false)
                };
                if glass_separate {
                    let top = ScissorRect {
                        x: 0,
                        y: 0,
                        width: size.width,
                        height: glass_height,
                    };
                    if glass_mix < 1.0 {
                        // Only the transition overlaps two backdrop draws. Both blur
                        // textures keep their original radii so they remain cached.
                        ends[layers] = push_background(false, 1.0);
                        layers += 1;
                        ends[layers] = push_background(true, glass_mix);
                        clips[layers] = Some(top);
                        layers += 1;
                    } else {
                        let bottom = ScissorRect {
                            y: glass_height,
                            height: size.height - glass_height,
                            ..top
                        };
                        for (glass, clip) in [(true, top), (false, bottom)] {
                            ends[layers] = push_background(glass, 1.0);
                            clips[layers] = Some(clip);
                            layers += 1;
                        }
                    }
                } else {
                    push_background(false, 1.0);
                }
                layer_from.0 = self.shapes.len();
            }
            match &layer.view {
                ScreenView::Menu(menu) => {
                    self.menu.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        width,
                        height,
                        menu,
                        layer.pose,
                        r.white,
                        r.logo.as_ref(),
                    );
                    // The buttons shift less than the background; hit-testing stays on
                    // the layout without it.
                    self.shapes
                        .transform_from(layer_from.0, &menu_map, [1.0; 4]);
                    // Glyphs move by whole pixels: a fraction would blur them.
                    self.text.transform_from(
                        layer_from.1,
                        &crate::parallax::snap_to_pixels(&menu_map),
                        [1.0; 4],
                    );
                }
                ScreenView::SongSelect(song_select) => {
                    let split = self.song_select.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        width,
                        height,
                        song_select,
                        layer.pose,
                        r.white,
                        Thumbs {
                            enabled: snapshot.thumbnails.enabled,
                            full: snapshot.thumbnails.full,
                            rows: &thumb_rows,
                            now_ns: info.wait.woke_ns,
                            // The flying logo stands in for the corner one (ADR-0210).
                            logo: r.logo.as_ref().filter(|_| snapshot.logo_flight.is_none()),
                        },
                    );
                    // The mod panel over the list's texts (ADR-0152).
                    // A preset's menu over the panel (ADR-0242).
                    // The corner logo over the list's texts (ADR-0186).
                    let splits = [split.logo, split.panel, split.popup];
                    for (shapes_at, text_at) in splits.into_iter().flatten() {
                        ends[layers] = (shapes_at, text_at, false);
                        layers += 1;
                    }
                }
                ScreenView::Results(results) => {
                    // The skin's own screen when it has a panel (ADR-0158).
                    match self.ranking.resolve(&snapshot.ranking) {
                        Some(skin) => {
                            // The beatmap's background under it, as McOsu's
                            // `drawSelectedBeatmapBackgroundImage` (ADR-0161); not blurred.
                            if let Some((uploads, fade)) = &self.backgrounds {
                                fade.push(
                                    &mut self.shapes,
                                    width,
                                    height,
                                    info.wait.woke_ns,
                                    // It rises with the results after the play's pause
                                    // (ADR-0236).
                                    layer.pose.opacity
                                        * slam_ui::choreography::results_rise(layer.pose.stage).0,
                                    1.0,
                                    |h| match uploads.get(h) {
                                        TextureState::Ready(region) => Some(region),
                                        _ => None,
                                    },
                                );
                                layer_from = (self.shapes.len(), self.text.len());
                            }
                            self.results.set_time(info.wait.woke_ns);
                            self.results.set_placement(snapshot.results_placement);
                            self.results.push_stable(
                                &mut self.shapes,
                                &mut self.text,
                                &mut self.glyphs,
                                width,
                                height,
                                results,
                                layer.pose,
                                r.white,
                                &skin,
                            );
                        }
                        None => {
                            // The beatmap's background under the screen B, dimmed so that
                            // its cards read (`results-b.png`); it rises with the results.
                            // Drawn as the song select draws it, with its parallax, so the
                            // two screens show one background across their transition
                            // (ADR-0249).
                            if let Some((uploads, fade)) = &self.backgrounds {
                                let shown = layer.pose.opacity
                                    * slam_ui::choreography::results_rise(layer.pose.stage).0;
                                let from = self.shapes.len();
                                fade.push(
                                    &mut self.shapes,
                                    width,
                                    height,
                                    info.wait.woke_ns,
                                    shown,
                                    1.0,
                                    |h| match uploads.get(h) {
                                        TextureState::Ready(region) => Some(in_place(region, h)),
                                        _ => None,
                                    },
                                );
                                self.shapes.transform_from(from, &background_map, [1.0; 4]);
                                self.shapes.push_shape(&slam_render::shape::Shape::new(
                                    r.white.texture,
                                    r.white.uv,
                                    [0.0, 0.0],
                                    [width, height],
                                    Color {
                                        a: RESULTS_B_DIM * shown,
                                        ..self.theme.background
                                    },
                                ));
                                layer_from = (self.shapes.len(), self.text.len());
                            }
                            self.results.set_placement(snapshot.results_placement);
                            // The miss browser over the screen's texts (ADR-0248).
                            if let Some((shapes_at, text_at)) = self.results.push(
                                &mut self.shapes,
                                &mut self.text,
                                &mut self.glyphs,
                                width,
                                height,
                                results,
                                layer.pose,
                                r.white,
                                info.wait.woke_ns,
                            ) {
                                ends[layers] = (shapes_at as u32, text_at as u32, false);
                                layers += 1;
                            }
                        }
                    }
                }
                ScreenView::Loader(frame) => {
                    // The song select's background stays under it, without the slide, and
                    // blurs harder as the screen comes in (ADR-0246). Going to play it goes
                    // with the screen's black: the play comes in out of black alone, with
                    // no glimpse of the background as the screen fades (ADR-0191). A play
                    // that starts in its intro shows its background lighter: the background
                    // goes only as dark as the play's (ADR-0249).
                    let now = info.wait.woke_ns;
                    let out = frame.out(now, &self.theme);
                    let shown = layer.pose.opacity * (1.0 - out * frame.out_dim);
                    // Into a play in its intro, the background clears and lightens to the
                    // play's own as the screen goes (ADR-0249).
                    let intro = snapshot.play_soft_start.filter(|_| out > 0.0);
                    let song_dim = self.backgrounds.as_ref().map_or(0.0, |(_, f)| f.dim());
                    if let (Some(intro), Some((_, fade))) = (intro, &mut self.backgrounds) {
                        fade.set_dim(song_dim + (intro - song_dim) * out);
                    }
                    let clear = if intro.is_some() { 1.0 - out } else { 1.0 };
                    let soft = clear
                        * if self.theme.effects {
                            slam_ui::anim::ease_out_cubic(slam_ui::anim::progress(
                                frame.since_ns,
                                now,
                                Theme::ns(self.theme.loader_fade_ms),
                            ))
                        } else {
                            1.0
                        };
                    if let Some((uploads, fade)) = &self.backgrounds
                        && shown > 0.0
                    {
                        let from = self.shapes.len();
                        fade.push(&mut self.shapes, width, height, now, shown, 1.0, |h| {
                            match uploads.get(h) {
                                TextureState::Ready(region) => Some(in_place(region, h)),
                                _ => None,
                            }
                        });
                        if soft > 0.0 {
                            fade.push(
                                &mut self.shapes,
                                width,
                                height,
                                now,
                                shown * soft,
                                1.0,
                                |h| match uploads.get(h) {
                                    TextureState::Ready(region) => Some(blurred_region(
                                        region,
                                        h,
                                        &r.loader_blurs,
                                        LOADER_BLUR_TEXTURES,
                                        size,
                                        loader_radius,
                                    )),
                                    _ => None,
                                },
                            );
                        }
                        // Into a play in its intro the parallax settles to the middle as
                        // the screen goes: the play's background does not move (ADR-0249).
                        let map = if intro.is_some() {
                            crate::parallax::aside_map(snapshot.aside * width, [width, height])
                                .then_after(&crate::parallax::layer_map(
                                    pointer,
                                    [width, height],
                                    self.theme.parallax_background,
                                    strength * (1.0 - out),
                                    true,
                                ))
                        } else {
                            background_map
                        };
                        self.shapes.transform_from(from, &map, [1.0; 4]);
                    }
                    if intro.is_some()
                        && let Some((_, fade)) = &mut self.backgrounds
                    {
                        fade.set_dim(song_dim);
                    }
                    layer_from = (self.shapes.len(), self.text.len());
                    self.loader.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        &mut self.settings,
                        frame,
                        &snapshot.loader_card,
                        width,
                        height,
                        layer.pose.opacity,
                        info.wait.woke_ns,
                        r.white,
                    );
                }
                ScreenView::SkinBuilder {
                    frame,
                    images,
                    thumbs,
                    seq,
                } => {
                    // The beatmap's background, as under the results screen B.
                    if let Some((uploads, fade)) = &self.backgrounds {
                        let from = self.shapes.len();
                        let shown = layer.pose.opacity * layer.pose.stage.fade();
                        fade.push(
                            &mut self.shapes,
                            width,
                            height,
                            info.wait.woke_ns,
                            shown,
                            1.0,
                            |h| match uploads.get(h) {
                                TextureState::Ready(region) => Some(in_place(region, h)),
                                _ => None,
                            },
                        );
                        self.shapes.transform_from(from, &background_map, [1.0; 4]);
                        self.shapes.push_shape(&slam_render::shape::Shape::new(
                            r.white.texture,
                            r.white.uv,
                            [0.0, 0.0],
                            [width, height],
                            Color {
                                a: RESULTS_B_DIM * shown,
                                ..self.theme.background
                            },
                        ));
                        layer_from = (self.shapes.len(), self.text.len());
                    }
                    self.builder_textures.acknowledge(*seq);
                    // The previews' textures are put in once uploaded; the clone shares
                    // the frame's lists.
                    let mut frame = frame.clone();
                    let sprite = |image: crate::menu_cursor::SkinImage| match self
                        .builder_textures
                        .get(image)?
                    {
                        TextureState::Ready(region) => Some(slam_ui::skin_builder::PreviewSprite {
                            texture: region.texture,
                            uv: region.uv,
                            size: [region.size.width as f32, region.size.height as f32],
                            density: image.scale,
                        }),
                        TextureState::Pending | TextureState::Failed(_) => None,
                    };
                    use slam_ui::skin_builder::Preview;
                    if let Some(now) = images[0].and_then(sprite) {
                        frame.now = Preview::Image(now);
                    }
                    if let Some(selected) = images[1].and_then(sprite) {
                        frame.selected = Preview::Image(selected);
                    }
                    let layout =
                        slam_ui::skin_builder::BuilderLayout::new(width, height, &self.theme);
                    if let Some((shapes_at, text_at)) = self.builder.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        &frame,
                        &layout,
                        layer.pose.opacity,
                        layer.pose.stage,
                        r.white,
                        info.wait.woke_ns,
                        &|n| thumbs.get(n).copied().and_then(sprite),
                    ) {
                        ends[layers] = (shapes_at as u32, text_at as u32, false);
                        layers += 1;
                    }
                }
                ScreenView::HudLayouts(frame) => {
                    // The beatmap's background, as under the results screen B.
                    if let Some((uploads, fade)) = &self.backgrounds {
                        let from = self.shapes.len();
                        let shown = layer.pose.opacity * layer.pose.stage.fade();
                        fade.push(
                            &mut self.shapes,
                            width,
                            height,
                            info.wait.woke_ns,
                            shown,
                            1.0,
                            |h| match uploads.get(h) {
                                TextureState::Ready(region) => Some(in_place(region, h)),
                                _ => None,
                            },
                        );
                        self.shapes.transform_from(from, &background_map, [1.0; 4]);
                        self.shapes.push_shape(&slam_render::shape::Shape::new(
                            r.white.texture,
                            r.white.uv,
                            [0.0, 0.0],
                            [width, height],
                            Color {
                                a: RESULTS_B_DIM * shown,
                                ..self.theme.background
                            },
                        ));
                        layer_from = (self.shapes.len(), self.text.len());
                    }
                    if let Some((shapes_at, text_at)) = self.hud_layouts.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        frame,
                        width,
                        height,
                        layer.pose.opacity,
                        layer.pose.stage,
                        r.white,
                        info.wait.woke_ns,
                    ) {
                        ends[layers] = (shapes_at as u32, text_at as u32, false);
                        layers += 1;
                    }
                }
                ScreenView::HudEditor { frame, .. } => {
                    if let Some((shapes_at, text_at)) = self.hud_editor.push(
                        &mut self.shapes,
                        &mut self.text,
                        &mut self.glyphs,
                        frame,
                        width,
                        height,
                        layer.pose.opacity,
                        layer.pose.stage,
                        self.hud_layouts.picture_rect(),
                        r.white,
                        info.wait.woke_ns,
                    ) {
                        ends[layers] = (shapes_at as u32, text_at as u32, false);
                        layers += 1;
                    }
                }
                // Drawn whole, without the transition's slide. Out of the screen before
                // play in its intro, its background stands in until the scene is in
                // (ADR-0249): the play does not open out of black then.
                ScreenView::Play(id) => {
                    let revealed = self.scene.as_ref().is_some_and(|(shown, ..)| shown == id)
                        && self.scene_reveal.shown_ns.is_some();
                    if let Some(dim) = snapshot.play_soft_start
                        && !revealed
                        && self.backgrounds.is_some()
                    {
                        // At the play's own dim in its intro, sharp, as it will show.
                        let now = info.wait.woke_ns;
                        // In the play's area, over what is around it (ADR-0261).
                        if scaled_play.is_some() {
                            push_around(
                                &mut self.shapes,
                                &mut self.backgrounds,
                                snapshot,
                                r,
                                window,
                                window,
                                loader_radius,
                                now,
                            );
                        }
                        let (at, [w, h]) = play_place;
                        let first = self.shapes.len();
                        let Some((uploads, fade)) = &mut self.backgrounds else {
                            continue;
                        };
                        let song = fade.dim();
                        fade.set_dim(dim);
                        fade.push(&mut self.shapes, w, h, now, 1.0, 1.0, |h| {
                            match uploads.get(h) {
                                TextureState::Ready(region) => Some(in_place(region, h)),
                                _ => None,
                            }
                        });
                        fade.set_dim(song);
                        if scaled_play.is_some() {
                            let map = Affine {
                                tx: at[0],
                                ty: at[1],
                                ..Affine::IDENTITY
                            };
                            self.shapes.transform_from(first, &map, [1.0; 4]);
                        }
                        ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
                        layers += 1;
                    }
                    if scaled_play.is_some() && revealed {
                        push_around(
                            &mut self.shapes,
                            &mut self.backgrounds,
                            snapshot,
                            r,
                            window,
                            window,
                            loader_radius,
                            info.wait.woke_ns,
                        );
                        play_around = Some(self.shapes.len() as u32);
                    }
                    if let Some(look) = self.leaving.as_ref().filter(|look| look.id == *id) {
                        let (at, look_size) = play_place;
                        self.shapes.push_shape(&slam_render::shape::Shape::new(
                            LOOK_TEXTURE,
                            slam_render::atlas::UvRect::FULL,
                            at,
                            look_size,
                            Color {
                                a: look.alpha(info.wait.woke_ns, &self.theme),
                                ..Color::WHITE
                            },
                        ));
                    }
                }
            }
            // The transition's scale, about the window's centre, for all the layer's quads
            // (ADR-0126).
            if layer.pose.scale != 1.0 {
                let centre = [width * 0.5, height * 0.5];
                self.shapes
                    .scale_from(layer_from.0, centre, layer.pose.scale);
                self.text.transform_from(
                    layer_from.1,
                    &Affine::about(centre, layer.pose.scale, 0.0, [0.0, 0.0]),
                    [1.0; 4],
                );
            }
            let play = matches!(layer.view, ScreenView::Play(_));
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, play);
            layers += 1;
        }
        // The logo flying between screens, over both (ADR-0210): it beats with the music
        // of whichever of them has a logo, the song select's first.
        if let (Some(place), Some(art)) = (snapshot.logo_flight, r.logo.as_ref()) {
            let beat = snapshot
                .layers
                .iter()
                .flatten()
                .find_map(|layer| match &layer.view {
                    ScreenView::SongSelect(select) => Some(&select.logo),
                    _ => None,
                })
                .or_else(|| {
                    snapshot
                        .layers
                        .iter()
                        .flatten()
                        .find_map(|layer| match &layer.view {
                            ScreenView::Menu(menu) => Some(&menu.logo),
                            _ => None,
                        })
                })
                .or(snapshot.logo_beat.as_ref());
            if let Some(beat) = beat {
                slam_ui::menu::view::push_logo(
                    &mut self.shapes,
                    art,
                    r.white,
                    &self.theme,
                    beat,
                    place.centre,
                    place.size,
                    place.opacity,
                    None,
                );
                if let Some((alpha, turns)) = snapshot.logo_arc {
                    slam_ui::choreography::push_loading_arc(
                        &mut self.shapes,
                        r.white,
                        place,
                        turns,
                        self.theme.text,
                        alpha,
                    );
                }
                ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
                layers += 1;
            }
        }
        // The toolbar over the menus, under the settings panel (ADR-0168); its tooltip is a
        // layer of its own, over the popup's texts.
        if let Some(views) = &mut self.display_views {
            views.show(
                &mut self.settings,
                snapshot.display_generation,
                snapshot.display_selection,
            );
        }
        if snapshot.toolbar.visible {
            // The player's popup lies on the playing beatmap's background, which is the
            // one the menus show (ADR-0178); looked up while it closes too.
            let cover = self.backgrounds.as_ref().and_then(|(uploads, fade)| {
                fade.visible(info.wait.woke_ns)
                    .into_iter()
                    .flatten()
                    .find_map(|h| match uploads.get(h) {
                        TextureState::Ready(region) => Some(region),
                        _ => None,
                    })
            });
            // The thumbnails of the playing track and the queue, when loaded (ADR-0127).
            let mut art = slam_ui::toolbar::PlayerArt {
                background: cover,
                ..slam_ui::toolbar::PlayerArt::default()
            };
            if let Some((uploads, _)) = &self.backgrounds {
                for (slot, handle) in art.thumbs.iter_mut().zip(snapshot.thumbnails.player) {
                    if let Some(handle) = handle
                        && let TextureState::Ready(region) = uploads.get(handle)
                    {
                        *slot = Some(region);
                    }
                }
            }
            let tip = self.toolbar.push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &mut self.settings,
                &snapshot.toolbar,
                &snapshot.now_playing,
                &art,
                width,
                height,
                info.wait.woke_ns,
                r.white,
            );
            if let Some((shapes_at, text_at)) = tip {
                ends[layers] = (shapes_at, text_at, false);
                layers += 1;
            }
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
            layers += 1;
        }
        // The settings panel over the screens and the play (ADR-0095).
        if let Some(panel) = &snapshot.panel {
            let settings = &panel.settings;
            push_backdrop(
                &mut self.shapes,
                &self.theme,
                r.white,
                width,
                height,
                panel.openness,
            );
            let split = self.settings.push_with_strip(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                panel_width(width, height, &self.theme),
                height,
                settings,
                panel_pose(panel.openness),
                r.white,
                info.wait.woke_ns,
                &mut |shapes, strip| self.skin_preview.push(shapes, strip),
            );
            // The list is clipped to its viewport; the scrollbar, an open list and the
            // tooltips lie over its texts.
            let end = (self.shapes.len() as u32, self.text.len() as u32);
            for layer in crate::panel_layers::panel_layers(&split, end) {
                ends[layers] = (layer.shapes_end, layer.text_end, false);
                clips[layers] = layer.clip;
                layers += 1;
            }
        }
        // The notification centre covers the screens and the toolbar.
        if let Some(content) = &snapshot.notifications {
            slam_ui::notifications::NotificationView::new(self.theme).push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &snapshot.notifications_frame,
                content,
                info.wait.woke_ns,
                r.white,
            );
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
            layers += 1;
        }
        // The exit hold dims the whole menu including the toolbar, without menu parallax.
        if let Some(menu) = exit_hold {
            self.menu.push_exit_hold(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                width,
                height,
                menu,
                1.0,
                r.white,
            );
            ends[layers] = (self.shapes.len() as u32, self.text.len() as u32, false);
            layers += 1;
        }
        let overlay_from = (self.shapes.len() as u32, self.text.len() as u32);
        // Where the exit's black is: over the texts too.
        let mut leaving_from = None;
        // Over every screen and the panel, under the FPS counter.
        if let Some(intro) = &snapshot.intro {
            // Settling on the menu's logo, whichever its style (ADR-0186).
            let logo = snapshot
                .layers
                .iter()
                .flatten()
                .find_map(|layer| match &layer.view {
                    ScreenView::Menu(menu) => Some(shown_logo(menu, &menu_map)),
                    _ => None,
                });
            self.intro.push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                intro,
                &IntroFrame {
                    width,
                    height,
                    white: r.white,
                    art: r.logo.as_ref(),
                    logo,
                    over_desktop,
                },
            );
        }
        if let Some(pin) = snapshot.toolbar.thrown_pin {
            self.toolbar.push_thrown_pin(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &mut self.settings,
                pin,
                height,
                info.wait.woke_ns,
                r.white,
            );
        }
        // The key hints of the screen, under the overlays.
        if let Some((room, centred)) = hint_room(snapshot, &self.theme, width, height) {
            self.key_hints.push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &snapshot.hints,
                room,
                centred,
                height,
                info.wait.woke_ns,
                r.white,
            );
        }
        self.volume.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            &snapshot.volume,
            width,
            height,
            info.wait.woke_ns,
            r.white,
        );
        // The replay toast, over every screen too (ADR-0154).
        self.toast.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            &snapshot.toast,
            &snapshot.toast_text,
            width,
            height,
            info.wait.woke_ns,
            r.white,
        );
        // The window of a skin change, over every screen and the play.
        self.skin_osd.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            &snapshot.skin_osd,
            width,
            height,
            info.wait.woke_ns,
            r.white,
            &mut |shapes, at| self.skin_preview.push_circle(shapes, &at),
        );
        self.fps.push(
            &mut self.shapes,
            &self.theme,
            &mut self.text,
            &mut self.glyphs,
            r.white,
        );
        // The menu cursor is the last of all, over the FPS counter, unless
        // gameplay draws its own (ADR-0124).
        let mut cursor = snapshot.menu_cursor;
        cursor.gameplay_cursor = gameplay && snapshot.play.state.hides_os_cursor();
        self.menu_cursor.push(
            &mut self.shapes,
            &self.theme,
            r.white,
            [width, height],
            info.wait.woke_ns,
            &cursor,
        );
        if let Some(elapsed_ns) = snapshot.leaving_ns {
            leaving_from = Some(self.shapes.len() as u32);
            let logo = snapshot
                .layers
                .iter()
                .flatten()
                .find_map(|layer| match &layer.view {
                    ScreenView::Menu(menu) => Some(shown_logo(menu, &menu_map)),
                    _ => None,
                });
            slam_ui::outro::push_outro(
                &mut self.shapes,
                &self.theme,
                r.white,
                r.logo.as_ref(),
                logo,
                width,
                height,
                elapsed_ns,
            );
        }
        if let Some((start, length)) = self.text_refresh {
            let shown = slam_ui::anim::progress(start, info.wait.woke_ns, length);
            if shown >= 1.0 {
                self.text_refresh = None;
            } else {
                let alpha = slam_ui::anim::ease_out_cubic(shown);
                self.text
                    .transform_from(0, &Affine::IDENTITY, [1.0, 1.0, 1.0, alpha]);
            }
        }
        r.renderer.begin_frame();
        r.text_renderer.begin_frame();
        r.outline_renderer.begin_frame();
        let gpu_textures = &r.textures;
        let projection = Projection::pixels(size);
        let blur_results = [
            r.blurs[0].blur.result(&r.device),
            r.blurs[1].blur.result(&r.device),
        ];
        let glass_results = [
            r.glass_blurs[0].blur.result(&r.device),
            r.glass_blurs[1].blur.result(&r.device),
        ];
        let loader_results = [
            r.loader_blurs[0].blur.result(&r.device),
            r.loader_blurs[1].blur.result(&r.device),
        ];
        // The held preview's picture once drawn; until then the last one, if any.
        let drawn = self
            .preview
            .as_ref()
            .filter(|held| held.drawn)
            .and_then(|held| held.target.as_ref());
        let preview_picture = drawn
            .or(self.preview_still.as_ref())
            .or(self.preview.as_ref().and_then(|held| held.target.as_ref()))
            .map(|(target, _)| r.device.render_target_texture(target));
        let look_picture = self
            .leaving
            .as_ref()
            .map(|look| r.device.render_target_texture(&look.target));
        let hud_pictures = self.hud_pictures.as_ref();
        // One missing texture loses the whole batch: a picture not there yet is plain.
        let plain = r.textures.get(r.white.texture);
        let hud_picture = hud_pictures.and_then(|p| p.picture(&r.device)).or(plain);
        let components = hud_pictures.and_then(|p| p.components(&r.device)).or(plain);
        let hud_thumbs: [_; crate::hud_preview::MAX_THUMBS] =
            std::array::from_fn(|i| hud_pictures.and_then(|p| p.thumb(&r.device, i)).or(plain));
        let texture = |id: TextureId| {
            if let Some(slot) = BLUR_TEXTURES.iter().position(|b| *b == id) {
                blur_results[slot]
            } else if let Some(slot) = GLASS_TEXTURES.iter().position(|b| *b == id) {
                glass_results[slot]
            } else if let Some(slot) = LOADER_BLUR_TEXTURES.iter().position(|b| *b == id) {
                loader_results[slot]
            } else if id == slam_ui::results::misses_view::PREVIEW_TEXTURE {
                preview_picture
            } else if id == LOOK_TEXTURE {
                look_picture
            } else if id == slam_ui::hud_screen::PREVIEW_TEXTURE {
                hud_picture
            } else if id == slam_ui::hud_editor::COMPONENTS_TEXTURE {
                components
            } else if let Some(slot) = slam_ui::hud_screen::thumb_slot(id) {
                hud_thumbs[slot]
            } else {
                gpu_textures.get(id)
            }
        };
        // A failed draw or present loses one frame; the next one tries again.
        let shapes = r
            .renderer
            .upload(&mut r.device, &self.shapes, &projection, texture);
        let text = r
            .text_renderer
            .upload(&mut r.device, &self.text, &projection, texture);
        let pointer = self.menu_cursor.pointer_pixels();
        let mut from = (around_end, 0);
        if around_end > 0
            && let Ok(uploaded) = &shapes
        {
            // Pushed first and in the area's units: with the area lifted it covers the
            // whole window.
            r.device.set_surface_area(None);
            let _ = r.renderer.draw_range(
                &mut r.device,
                uploaded,
                &self.shapes,
                0..around_end,
                texture,
            );
            r.device.set_surface_area(everything);
        }
        for (i, &(shapes_end, text_end, play)) in ends[..layers].iter().enumerate() {
            if play {
                // Only the scene of the play on the layer: another one's snapshot would
                // mislead its views.
                if let Some((id, scene, gpu)) = &mut self.scene
                    && scene_on_layers(snapshot, *id)
                    && let Some((shown, hud)) = self.scene_reveal.alphas(info.wait.woke_ns)
                {
                    // Out of the screen before play in its intro it does not rise from
                    // black: its background stood in for it (ADR-0249).
                    let shown = if snapshot.play_soft_start.is_some() {
                        1.0
                    } else {
                        shown
                    };
                    scene.set_reveal(shown, hud);
                    scene.set_exit(snapshot.play_exit);
                    scene.show_leaderboard(snapshot.leaderboard);
                    // Over the screen it enters from (a 200 ms transition), the background
                    // must hide that screen even when fully dimmed.
                    let over_layer = i > 0;
                    scene.set_border(snapshot.playfield_border);
                    // The play in its own part of the window, over what is around it.
                    let play_from = play_around.map_or(from.0, |end| end.max(from.0));
                    if let (Some(area), Ok(uploaded)) = (scaled_play, &shapes) {
                        let _ = r.renderer.draw_range(
                            &mut r.device,
                            uploaded,
                            &self.shapes,
                            from.0..play_from,
                            texture,
                        );
                        r.device.set_surface_area(Some(area));
                    }
                    from.0 = play_from;
                    let pointer = pointer.map(|[x, y]| match scaled_play {
                        Some(area) => [x - area.x as f32, y - area.y as f32],
                        None => [x, y],
                    });
                    scene.draw(
                        gpu,
                        &mut r.device,
                        play_size,
                        info.wait.woke_ns,
                        &snapshot.play,
                        pointer,
                        None,
                        over_layer,
                    );
                    if scaled_play.is_some() {
                        r.device.set_surface_area(everything);
                    }
                }
                // The play's old look, fading over the new one.
                if shapes_end > from.0
                    && let Ok(uploaded) = &shapes
                {
                    let _ = r.renderer.draw_range(
                        &mut r.device,
                        uploaded,
                        &self.shapes,
                        from.0..shapes_end,
                        texture,
                    );
                }
                from = (shapes_end, text_end);
                continue;
            }
            if clips[i].is_some() {
                r.device.set_scissor(clips[i]);
            }
            if let Ok(uploaded) = &shapes {
                let _ = r.renderer.draw_range(
                    &mut r.device,
                    uploaded,
                    &self.shapes,
                    from.0..shapes_end,
                    texture,
                );
            }
            if let Ok(uploaded) = &text {
                let _ = r.text_renderer.draw_range(
                    &mut r.device,
                    uploaded,
                    &self.text,
                    from.1..text_end,
                    texture,
                );
            }
            if clips[i].is_some() {
                r.device.set_scissor(None);
            }
            from = (shapes_end, text_end);
        }
        if let Ok(uploaded) = &shapes {
            let _ = r.renderer.draw_range(
                &mut r.device,
                uploaded,
                &self.shapes,
                overlay_from.0..leaving_from.unwrap_or(self.shapes.len() as u32),
                texture,
            );
        }
        if let Ok(uploaded) = &text {
            let _ = r.text_renderer.draw_range(
                &mut r.device,
                uploaded,
                &self.text,
                overlay_from.1..self.text.len() as u32,
                texture,
            );
        }
        if let (Some(mut from), Ok(uploaded)) = (leaving_from, &shapes) {
            if everything.is_some() {
                // The exit's black is its first shape: over what is around the area too.
                r.device.set_surface_area(None);
                let _ = r.renderer.draw_range(
                    &mut r.device,
                    uploaded,
                    &self.shapes,
                    from..from + 1,
                    texture,
                );
                r.device.set_surface_area(everything);
                from += 1;
            }
            let _ = r.renderer.draw_range(
                &mut r.device,
                uploaded,
                &self.shapes,
                from..self.shapes.len() as u32,
                texture,
            );
        }
        if !self.outlines.is_empty()
            && let Ok(uploaded) =
                r.outline_renderer
                    .upload(&mut r.device, &self.outlines, &projection, texture)
        {
            let _ = r.outline_renderer.draw_range(
                &mut r.device,
                &uploaded,
                &self.outlines,
                0..self.outlines.len() as u32,
                texture,
            );
        }
        if let Some(camera) = &mut self.camera
            && let Some(name) = camera.due(snapshot.tour)
            && let Some(pixels) = B::read_frame(&mut r.device, window)
        {
            camera.save(name, window.width, window.height, pixels);
        }
        // One atomic load in a frame without a request (ADR-0206).
        // Not on a frame without a surface (minimised): the request waits for a real one.
        if let Some(grabber) = &self.screenshots
            && !window.is_empty()
            && grabber.requested()
        {
            // The whole window, with what is around a scaled picture.
            grabber.grab::<B>(&mut r.device, window);
        }
        let _ = r.device.present();
        self.shown.store(true, Ordering::Release);
    }

    fn stop(&mut self) {
        let Resources {
            mut device,
            mut textures,
            renderer,
            text_renderer,
            outline_renderer,
            blurs,
            glass_blurs,
            loader_blurs,
            ..
        } = self.resources.take().expect("started");
        for slot in blurs.into_iter().chain(glass_blurs).chain(loader_blurs) {
            slot.blur.destroy(&mut device);
        }
        retire(&mut self.scene, &mut self.scene_trash, &mut device);
        retire_incoming(&mut self.incoming, &mut self.scene_trash, &mut device);
        retire_look(&mut self.leaving, &mut self.scene_trash, &mut device);
        retire_preview(
            &mut self.preview,
            &mut self.preview_still,
            false,
            &mut self.scene_trash,
            &mut device,
        );
        if let Some((still, _)) = self.preview_still.take() {
            device.destroy_render_target(still);
        }
        if let Some(pictures) = &mut self.hud_pictures {
            pictures.clear(&mut device);
        }
        renderer.destroy(&mut device);
        text_renderer.destroy(&mut device);
        outline_renderer.destroy(&mut device);
        for texture in textures.drain() {
            device.destroy_texture(texture);
        }
        self.surface = B::release(device).expect("release the render device");
    }
}

impl<B: render::Backend> View<B> {
    fn request_glyphs(&mut self) -> usize {
        glyphs_pending(
            &mut self.glyphs,
            &self.menu,
            &self.song_select,
            &self.results,
            &self.settings,
            |glyphs| self.fps.request_glyphs(glyphs),
            &self.volume,
            &self.toast,
            &self.toolbar,
        )
    }
}

/// Asks `glyphs` for every glyph of the screens' texts; how many are not ready yet.
#[allow(clippy::too_many_arguments)]
fn glyphs_pending(
    glyphs: &mut GlyphCache,
    menu: &MenuView,
    song_select: &SongSelectView,
    results: &ResultsView,
    settings: &SettingsView,
    fps: impl FnOnce(&mut GlyphCache) -> usize,
    volume: &VolumeView,
    toast: &slam_ui::toast::ToastView,
    toolbar: &slam_ui::toolbar::ToolbarView,
) -> usize {
    menu.request_glyphs(glyphs)
        + song_select.request_glyphs(glyphs)
        + results.request_glyphs(glyphs)
        + settings.request_glyphs(glyphs)
        + fps(glyphs)
        + volume.request_glyphs(glyphs)
        + toast.request_glyphs(glyphs)
        + toolbar.request_glyphs(glyphs)
}

/// The backend `name` names if this build has it, else the first available one.
fn pick_backend(name: Option<&str>, available: &[Backend]) -> Option<Backend> {
    let named = name.and_then(|name| {
        let backend = Backend::from_name(name).filter(|b| available.contains(b));
        if backend.is_none() {
            tracing::warn!("audio: backend {name} is not available, taking the first one");
        }
        backend
    });
    named.or_else(|| available.first().copied())
}

/// The device to open: the saved one while the backend still lists it, else the default.
/// An endpoint can vanish between runs (unplugged, or recreated with a new id when its
/// format changes on Windows); opening it would leave the game without sound. `listed` is
/// `None` when the backend cannot list its devices: the saved one is tried as is.
fn pick_device(saved: Option<&str>, listed: Option<&[slam_audio::DeviceInfo]>) -> Option<String> {
    let saved = saved?;
    match listed {
        Some(devices) if !devices.iter().any(|d| d.id == saved) => {
            tracing::warn!("audio: device {saved} is gone, taking the default one");
            None
        }
        _ => Some(saved.to_owned()),
    }
}

/// The output devices of the backend the settings pick, for the settings screen (#286):
/// at the start, then by the output thread each time the screen opens (ADR-0089). Empty if
/// the backend cannot list them.
fn output_devices(settings: &crate::settings::Audio) -> Vec<slam_audio::DeviceInfo> {
    let Some(backend) = pick_backend(settings.backend.as_deref(), Backend::available()) else {
        return Vec::new();
    };
    slam_audio::devices(backend).unwrap_or_else(|e| {
        tracing::warn!("audio: cannot list the output devices: {e}");
        Vec::new()
    })
}

/// Where the background comes from (ADR-0119): on the main menu, the skin's folder or the
/// beatmap whose music plays, as `setting` says; elsewhere the song select's selection.
fn background_source<'a>(
    on_menu: bool,
    setting: MenuBackground,
    files: &'a Arc<SongFiles>,
    menu_track: Option<(usize, usize)>,
    selected: Option<(usize, usize)>,
    skin: Option<&'a Arc<Path>>,
) -> BackgroundSource<'a> {
    match (on_menu, setting) {
        (true, MenuBackground::Skin) => BackgroundSource::Skin(skin),
        (true, _) => BackgroundSource::Beatmap {
            files,
            selected: menu_track,
        },
        (false, _) => BackgroundSource::Beatmap { files, selected },
    }
}

/// A random difficulty with an audio file in `files`, for the main menu (ADR-0090): a few
/// tries, `None` for a library without one.
fn random_track(rng: &mut u64, files: &SongFiles) -> Option<Picked> {
    for _ in 0..8 {
        // xorshift64; never 0 once seeded non-zero.
        *rng ^= *rng << 13;
        *rng ^= *rng >> 7;
        *rng ^= *rng << 17;
        let index = (*rng % files.len().max(1) as u64) as usize;
        let set = files.get(index)?;
        if let Some((difficulty, file)) = set.iter().enumerate().find(|(_, f)| f.audio.is_some()) {
            return Some(Picked {
                path: file.audio.clone()?,
                preview_ms: file.preview_ms,
                at: (index, difficulty),
            });
        }
    }
    None
}

/// Opens outputs and lists devices on the output thread (ADR-0089).
struct AppOpener {
    registry: Arc<FontRegistry>,
    theme: Theme,
    localizer: Arc<Localizer>,
}

impl output::Opener for AppOpener {
    type Audio = Audio;
    type Stream = slam_audio::OutputStream;

    fn open(
        &mut self,
        settings: &crate::settings::Audio,
    ) -> Result<(Audio, slam_audio::OutputStream), String> {
        open_audio(settings)
    }

    fn devices(&mut self, settings: &crate::settings::Audio) -> Vec<slam_audio::DeviceInfo> {
        output_devices(settings)
    }

    fn view(
        &mut self,
        devices: &[slam_audio::DeviceInfo],
        saved: Option<&str>,
    ) -> Option<DropdownView> {
        Some(rows::device_view(
            &self.registry,
            self.theme,
            &self.localizer,
            devices.to_vec(),
            saved,
        ))
    }
}

/// Opens the output the settings name with the mixer and music player.
fn open_audio(
    settings: &crate::settings::Audio,
) -> Result<(Audio, slam_audio::OutputStream), String> {
    let backend = pick_backend(settings.backend.as_deref(), Backend::available())
        .ok_or("no audio backend in this build")?;
    // Listed for the chosen device's check and for the name the offset row shows.
    let listed = slam_audio::devices(backend).ok();
    let device = pick_device(settings.device.as_deref(), listed.as_deref());
    // The device the output plays to: the named one, else the one the system names for us.
    let device_id = device
        .clone()
        .or_else(|| slam_audio::default_device(backend).ok().flatten());
    // The device's own rate spares the system a resampler and lets WASAPI LowLatency
    // and Exclusive open (ADR-0102).
    let sample_rate = slam_audio::stream_rate(slam_audio::device_rate(backend, device.as_deref()));
    tracing::info!(sample_rate, "audio: mixer rate");
    let (mut mixer, mut mixer_handle) = slam_audio::mixer(&MixerConfig {
        sample_rate,
        channels: CHANNELS,
        ..MixerConfig::default()
    })
    .map_err(|e| e.to_string())?;
    let (music, mut player) = slam_audio::music(&MusicConfig {
        sample_rate,
        channels: CHANNELS,
        ..MusicConfig::default()
    })
    .map_err(|e| e.to_string())?;
    mixer.set_music(music).map_err(|e| e.to_string())?;
    let mut previews = Vec::with_capacity(2);
    for _ in 0..2 {
        let (music, mut preview) = slam_audio::music(&MusicConfig {
            sample_rate,
            channels: CHANNELS,
            ..MusicConfig::default()
        })
        .map_err(|e| e.to_string())?;
        mixer.add_music(music).map_err(|e| e.to_string())?;
        preview
            .set_volume(Volumes::of(settings).menu_music)
            .map_err(|e| e.to_string())?;
        previews.push(preview);
    }
    let previews: [MusicPlayer; 2] = previews
        .try_into()
        .map_err(|_| "two menu decks".to_owned())?;
    let volumes = Volumes::of(settings);
    mixer_handle
        .set_master_gain(volumes.master)
        .map_err(|e| e.to_string())?;
    player
        .set_volume(volumes.music)
        .map_err(|e| e.to_string())?;
    mixer_handle
        .set_group_gain(VoiceGroup::Hitsounds, volumes.hitsounds)
        .map_err(|e| e.to_string())?;
    mixer_handle
        .set_group_gain(VoiceGroup::Effects, volumes.effects)
        .map_err(|e| e.to_string())?;
    mixer_handle
        .set_group_delay(VoiceGroup::Hitsounds, volumes.hitsound_delay_ms)
        .map_err(|e| e.to_string())?;
    let stream = slam_audio::open_output(
        backend,
        StreamConfig {
            device,
            sample_rate,
            channels: CHANNELS,
            buffer_frames: settings.buffer_frames,
            name: "SLAM".to_owned(),
        },
        Box::new(mixer),
    )
    .map_err(|e| e.to_string())?;
    let audio = Audio {
        output: Arc::clone(stream.position()),
        music: Arc::clone(player.position()),
        player,
        previews,
        mixer: mixer_handle,
        volumes: AppliedVolumes::new(volumes),
        sample_rate,
        counters: Arc::clone(stream.counters()),
        buffer_frames: stream.config().buffer_frames,
        device: output_device(backend, device_id.as_deref(), listed.as_deref()),
    };
    // Once the output is open: a failed open keeps the last backend that did.
    crate::feedback::set_audio(format!("{backend:?}"));
    Ok((audio, stream))
}

/// The key the offset of the device `id` is saved under: `<backend>:<id>`, or
/// `<backend>:default` when the backend did not tell (ADR-0231). The name is the one `listed`
/// has for it. Allocates: call it where outputs open.
fn output_device(
    backend: Backend,
    id: Option<&str>,
    listed: Option<&[slam_audio::DeviceInfo]>,
) -> rows::OutputDevice {
    let key = format!("{}:{}", backend.name(), id.unwrap_or("default"));
    let name = id.and_then(|id| {
        listed?
            .iter()
            .find(|d| d.id == id)
            .map(|d| Arc::<str>::from(d.name.as_str()))
    });
    rows::OutputDevice {
        key: key.into(),
        name,
    }
}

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

/// Parses the arguments of the window: `--songs DIR`.
/// The game's command line: the songs folder and the files to import (ADR-0197).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct GameArgs {
    pub songs: Option<PathBuf>,
    /// Files with an import extension, imported as if dropped on the window.
    pub open: Vec<PathBuf>,
}

pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<GameArgs, String> {
    let mut parsed = GameArgs::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--songs" => parsed.songs = Some(args.next().ok_or("--songs needs a value")?.into()),
            _ if crate::import::classify(Path::new(&arg)).is_some() => {
                parsed.open.push(arg.into());
            }
            _ => return Err(format!("unexpected argument {arg}")),
        }
    }
    Ok(parsed)
}

/// The settings of `slam.toml` in the settings folder, created with the defaults if missing;
/// `songs` from the command line overrides the file's folder. Without either, an osu!stable
/// install found in the usual places gives the folder, saved to the file (ADR-0064). Without
/// a settings folder or with a broken file, the defaults.
pub fn load_settings(songs: Option<PathBuf>) -> Settings {
    let dirs = Dirs::detect();
    let settings = match &dirs {
        Some(dirs) => {
            let loaded = crate::settings::load_or_create(&dirs.settings_file());
            let mut settings = loaded.settings;
            if let Some(scale) = loaded.legacy_hit_error_scale {
                migrate_hit_error_scale(dirs, &mut settings, scale);
            }
            let store = crate::hud_layouts::LayoutStore::in_data_dir(dirs);
            crate::hud_layouts::migrate::refresh_migrated_copies(&store);
            settings
        }
        None => {
            tracing::warn!("settings: no settings folder, using the defaults");
            Settings::default()
        }
    };
    let mut settings = with_songs(settings, songs);
    if settings.paths.songs.is_none()
        && let Some(found) = crate::settings::stable::detect()
    {
        tracing::info!("songs: found osu!stable songs at {}", found.display());
        if let Some(dirs) = &dirs
            && let Err(e) = crate::settings::saver::write_songs(&dirs.settings_file(), &found)
        {
            tracing::warn!("settings: {e}");
        }
        settings.paths.songs = Some(found);
    }
    settings
}

/// Moves the retired `gameplay.hit_error_scale` into a HUD layout and rewrites the settings
/// file without the key (ADR-0109). Failures are warnings: the play goes on with the layout
/// as it is.
fn migrate_hit_error_scale(dirs: &Dirs, settings: &mut Settings, scale: f64) {
    let localizer = match interface_localizer(settings) {
        Ok(localizer) => localizer,
        Err(e) => {
            tracing::warn!("hud: cannot migrate the hit error meter size: {e}");
            return;
        }
    };
    let store = crate::hud_layouts::LayoutStore::in_data_dir(dirs);
    if crate::hud_layouts::migrate::migrate_on_startup(&store, settings, scale, &localizer)
        && let Err(e) = crate::settings::saver::write(&dirs.settings_file(), settings.clone())
    {
        tracing::warn!("settings: {e}");
    }
}

/// `settings` with the songs folder of the command line, if given.
fn with_songs(mut settings: Settings, songs: Option<PathBuf>) -> Settings {
    if songs.is_some() {
        settings.paths.songs = songs;
    }
    settings
}

/// Opens the window with the main menu and runs until it is closed. With a songs folder, the
/// song select lists the beatmap sets of that folder.
pub fn run(settings: Settings, open: Vec<PathBuf>) -> Result<(), String> {
    // Read once, before SDL starts; a change at runtime waits for a restart (ADR-0097).
    slam_input::set_video_driver(settings.window.video_driver);
    let (state, position) = (settings.window.state(), settings.window.windowed_position);
    let window = |kind| {
        match kind {
            WindowKind::OpenGl => InputWindow::new_opengl_behind_intro("SLAM", state, position),
            WindowKind::Native => InputWindow::new_native_in("SLAM", state, position),
        }
        .map_err(|e| e.to_string())
    };
    render::run(
        settings.window.renderer.to_backend(),
        slam_input::PriorityRequest::High,
        window,
        App(settings, open),
    )?
}

struct App(Settings, Vec<PathBuf>);

impl WithBackend for App {
    type Output = Result<(), String>;

    fn run<B: render::Backend>(self, window: InputWindow, opened: Opened<B>) -> Self::Output {
        run_with(self.0, self.1, window, opened)
    }
}

/// The built-in languages with the settings' language active; an unknown one stays English.
fn interface_localizer(settings: &Settings) -> Result<Localizer, String> {
    let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
    if let Some(language) = &settings.general.language
        && let Err(e) = localizer.set_language(language)
    {
        tracing::warn!("settings: general.language: {e}, using English");
    }
    Ok(localizer)
}

/// The interface theme the settings ask for (ADR-0117, ADR-0118): `live` (with the settings
/// screen's edits) at `ui_scale`, the menu scale now shown, which follows the setting
/// smoothly (ADR-0230, [`ScaleMotion`]).
pub fn interface_theme(live: &Settings, ui_scale: f32) -> Theme {
    let general = &live.general;
    let mut theme = Theme::new(general.colour_scheme, ui_scale)
        .with_effects(general.effects)
        .with_animations(general.animations, general.animation_speed as f32)
        .with_hotkey_hints(general.show_hotkey_hints)
        .with_shadow(if general.shadows {
            general.shadow_strength as f32
        } else {
            0.0
        })
        .with_cursor_fx(CursorFx {
            rotate: general.cursor_rotate,
            // The menu pointer no longer spins while resting (ADR-0167).
            spin: false,
            trail: general.cursor_trail,
            ripple: general.cursor_ripple,
        });
    // The background blur is its own switch, whatever the effects say (ADR-0136).
    theme.background_blur = if general.blur {
        theme.background_blur * (general.blur_strength as f32).clamp(0.0, 2.0)
    } else {
        0.0
    };
    theme.toolbar_style = general.toolbar_style;
    theme.toolbar_fade_length =
        (general.toolbar_fade_length as f32).clamp(0.0, slam_ui::toolbar::MAX_FADE_LENGTH);
    theme.toolbar_visibility = general.toolbar_visibility;
    // SLAM's results screen keeps clear of the bar when it stays over it (ADR-0249).
    theme.results_toolbar = general.results_toolbar.shown(false);
    theme.pinned_style = general.pinned_style;
    theme.toolbar_player = general.toolbar_player;
    theme.toolbar_player_scale = general.toolbar_player_scale as f32;
    theme.toolbar_height = general.toolbar_height as f32;
    theme.toolbar_icon_share = general.toolbar_icon_size as f32;
    theme.toolbar_chip_width = general.toolbar_chip_width as f32;
    theme.toolbar_popup_width = general.toolbar_popup_width as f32;
    theme.toolbar_popup_height = general.toolbar_popup_height as f32;
    theme.toolbar_floating_margins = [
        general.toolbar_margin_top as f32,
        general.toolbar_margin_right as f32,
        general.toolbar_margin_bottom as f32,
        general.toolbar_margin_left as f32,
    ];
    theme.song_set_height = live.song_select.set_height;
    theme.song_difficulty_height = live.song_select.difficulty_height;
    theme.song_difficulty_info = live.song_select.difficulty_info;
    theme.song_info_width_mult = live.song_select.info_width.clamp(0.5, 1.5);
    theme.song_info_height_mult = live.song_select.info_height.clamp(0.5, 1.5);
    theme.song_info_auto_width = live.song_select.info_auto_width;
    theme.song_curve = live.song_select.curve.clamp(0.0, 2.0);
    // The selected card's pattern turns off with its setting (ADR-0210).
    if !live.song_select.selected_pattern {
        theme.pattern_card = 0.0;
    }
    theme
}

fn run_with<B: render::Backend>(
    settings: Settings,
    open: Vec<PathBuf>,
    mut window: InputWindow,
    opened: Opened<B>,
) -> Result<(), String> {
    let Opened {
        surface,
        limits,
        size_in_pixels: (pixels_w, pixels_h),
        priority,
    } = opened;
    crate::gpu::log_priority(&priority);
    let theme = interface_theme(&settings, settings.general.menu_scale);
    let scale = window.window_scale();
    let pixels_per_point = scale.pixels_per_point();
    let initial_size = pack_size(pixels_w, pixels_h);
    let surface_size = Arc::new(AtomicU64::new(initial_size));
    let registry = Arc::new(FontRegistry::with_builtin());
    let glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits))
        .map_err(|e| e.to_string())?;
    let localizer = Arc::new(interface_localizer(&settings)?);
    let mut state = ShellState::new(theme, pixels_w as f32, pixels_h as f32, pixels_per_point)
        .with_settings(settings.clone())
        .with_profiles(
            crate::settings::Dirs::detect()
                .map(|dirs| {
                    crate::skin_profiles::list_for(
                        &dirs.skin_profiles(),
                        settings.skin.name.as_deref(),
                    )
                })
                .unwrap_or_default(),
        )
        .with_devices(output_devices(&settings.audio))
        .with_playlists(match crate::settings::Dirs::detect() {
            Some(dirs) => crate::playlists::Playlists::load(dirs.playlists()),
            None => crate::playlists::Playlists::default(),
        })
        .with_notification_history(match Dirs::detect() {
            Some(dirs) => {
                crate::notifications::History::load(dirs.data.join(crate::notifications::FILE_NAME))
            }
            None => crate::notifications::History::default(),
        })
        .with_fonts(Arc::clone(&registry))
        .with_pointer(window.pointer())
        .with_clipboard(window.clipboard());
    state.set_localizer(Arc::clone(&localizer));
    let shown = Arc::new(AtomicBool::new(false));
    let intro_kind = if settings.general.intro
        && settings.general.animations != slam_ui::theme::Animations::Off
    {
        IntroKind::Rifts
    } else {
        IntroKind::FadeIn
    };
    state = state.with_intro(intro_kind, Arc::clone(&shown));
    let intro_view = IntroView::new(&registry, theme);
    // Laid out again in another language by the `slam-language` thread (ADR-0091).
    let language::InterfaceViews {
        menu,
        song_select,
        results,
        settings: settings_view,
        fps: fps_view,
        volume: mut volume_view,
        toast: mut toast_view,
        skin_osd: skin_osd_view,
        key_hints: key_hints_view,
        toolbar: mut toolbar_view,
        loader: loader_view,
        builder: builder_view,
        hud_layouts: hud_layouts_view,
        hud_editor: hud_editor_view,
        ..
    } = language::interface_views(&registry, theme, &localizer, state.rows(), &settings);
    // Its first showing would otherwise lay out and grow its lines in a frame (ADR-0145).
    volume_view.lay_out_for(pixels_w as f32, pixels_h as f32);
    toast_view.lay_out_for(pixels_w as f32, pixels_h as f32);
    toolbar_view.lay_out_for(pixels_w as f32, pixels_h as f32);
    let (language_link, language_views, _language) = match language::spawn(
        Arc::clone(&registry),
        Arc::clone(&localizer),
        Arc::clone(&surface_size),
    ) {
        Ok((link, views, thread)) => (Some(link), Some(views), Some(thread)),
        Err(e) => {
            tracing::warn!("language: cannot start the thread: {e}");
            (None, None, None)
        }
    };
    // Joined when `run` returns, after the engine: it writes what is still queued.
    let (saver, saver_thread) = match Dirs::detect() {
        Some(dirs) => match crate::settings::saver::spawn(dirs.settings_file()) {
            Ok((link, thread)) => (Some(link), Some(thread)),
            Err(e) => {
                tracing::warn!("settings: cannot start the saver: {e}");
                (None, None)
            }
        },
        None => (None, None),
    };
    // The thumbnail thread is joined when `run` returns, after the engine (ADR-0127).
    let mut thumb_worker = None;
    let mut thumb_shown = None;
    // The library thread is joined when `run` returns, after the engine.
    let (skin_views, _library, backgrounds) = {
        let scanning_localizer = Arc::clone(&localizer);
        let scanning = Box::new(move |count: usize| {
            let mut args = slam_ui::i18n::FluentArgs::new();
            args.set("count", count);
            scanning_localizer
                .format("song-select-scanning", Some(&args))
                .into_owned()
        });
        let dialog = window.folder_dialog();
        let settings_file = Dirs::detect().map(|dirs| dirs.settings_file());
        let folders = crate::songs::Folders {
            open: Box::new(move |start, done| dialog.open(start, done)),
            resolve: |folder| {
                crate::settings::stable::songs_of(folder, &crate::settings::stable::RealFs)
            },
            save: Box::new(move |songs| {
                if let Some(file) = &settings_file
                    && let Err(e) = crate::settings::saver::write_songs(file, songs)
                {
                    tracing::warn!("settings: {e}");
                }
            }),
            skins: {
                let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
                Box::new(move |songs| {
                    let names: Vec<String> = crate::settings::skins::skin_dirs(songs)
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect();
                    let options = rows::skin_options(&localizer, &names);
                    let texts = crate::skin_manage::picker_texts(&localizer, &names);
                    let view = DropdownView::new(Arc::clone(&registry), theme, &options)
                        .with_picker(Arc::clone(&registry), &rows::skin_picker_labels(&localizer))
                        .with_picker_texts(&texts.0, &texts.1);
                    crate::songs::SkinList {
                        names,
                        view: Some(view),
                        texts: Some(texts),
                    }
                })
            },
            relabel: {
                let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
                let language = Arc::clone(&localizer);
                crate::songs::SkinRelabel {
                    names: state.rows().skins().to_vec(),
                    language: Box::new(move || language.generation()),
                    view: Box::new(move |names| {
                        let options = rows::skin_options(&localizer, names);
                        Some(
                            DropdownView::new(Arc::clone(&registry), theme, &options).with_picker(
                                Arc::clone(&registry),
                                &rows::skin_picker_labels(&localizer),
                            ),
                        )
                    }),
                }
            },
        };
        // Without the menu's texture loader the song select shows the theme's background.
        let loader_config = TextureLoaderConfig {
            max_textures: MAX_BACKGROUNDS + crate::thumbnails::MAX_HANDLES,
            request_capacity: 128,
            job_capacity: 8,
            ..TextureLoaderConfig::new(limits)
        };
        let (loader, fade) = match texture_loader(&loader_config) {
            Ok((requests, uploads)) => {
                let (picker, loader, fade) = crate::backgrounds::link(requests);
                state = state.with_backgrounds(picker);
                let cache = Dirs::detect().map(|dirs| dirs.cache());
                let loader = match crate::thumbnails::link(
                    cache,
                    theme.song_thumbnail_aspect,
                    theme.song_thumbnail_wide_aspect,
                    loader_config.image_limits(),
                ) {
                    Ok((thumbnails, bridge, worker, shown)) => {
                        state = state.with_thumbnails(thumbnails);
                        thumb_worker = Some(worker);
                        thumb_shown = Some(shown);
                        loader.with_thumbnails(bridge)
                    }
                    Err(e) => {
                        tracing::warn!("thumbnails: cannot start the thread: {e}");
                        loader
                    }
                };
                (Some(loader), Some((uploads, fade)))
            }
            Err(e) => {
                tracing::warn!("backgrounds: cannot start the texture loader: {e}");
                (None, None)
            }
        };
        let (picker, reader) = crate::details::link();
        let reader = match Dirs::detect() {
            Some(dirs) => reader.with_scores(dirs.scores()),
            None => reader,
        };
        state = state.with_details(picker);
        let (link, skin_views, thread) = crate::songs::spawn(
            settings.paths.songs.clone(),
            folders,
            scanning,
            loader,
            Some(reader),
            Some(crate::songs::StarsConfig {
                cache: Dirs::detect().map(|dirs| dirs.cache().join("stars.bin")),
                calculator: crate::stars::rosu_calculator(),
                version: slam_osu::stars::CALCULATOR_VERSION,
            }),
        )
        .map_err(|e| e.to_string())?;
        state = state.with_songs(link);
        // The settings follow skin folders added or removed, the menu and a play the files
        // of the skin in use (ADR-0200).
        match crate::skin_watch::SkinWatch::spawn() {
            Ok(watch) => state = state.with_skin_watch(watch),
            Err(e) => tracing::warn!("skin watch: cannot start the thread: {e}"),
        }
        (Some(skin_views), thread, fade)
    };
    // The skin's cursor for the menus; it ends once the update side drops its link.
    let mut cursor_thread = None;
    let mut cursor_shown = None;
    let cursor_uploads = match crate::menu_cursor::spawn(&TextureLoaderConfig::new(limits)) {
        Ok((link, uploads, shown, thread)) => {
            state = state.with_skin_cursor(link);
            cursor_thread = Some(thread);
            cursor_shown = Some(shown);
            Some(uploads)
        }
        Err(e) => {
            tracing::warn!("menu cursor: cannot start the loader: {e}");
            None
        }
    };
    // The HUD layouts thread (ADR-0195); it ends once the update side drops its link.
    let layout_views = match Dirs::detect() {
        Some(dirs) => {
            let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
            let dropdown: crate::hud_layouts::worker::LayoutDropdown = Box::new(move |own| {
                let options = rows::layout_options(&localizer, own);
                DropdownView::new(Arc::clone(&registry), theme, &options)
            });
            let store = crate::hud_layouts::LayoutStore::in_data_dir(&dirs);
            state = state.with_layout_store(store.clone());
            match crate::hud_layouts::worker::LayoutsLink::spawn(store, dropdown) {
                Ok((link, views)) => {
                    state = state.with_layouts_link(link);
                    Some(views)
                }
                Err(e) => {
                    tracing::warn!("HUD layouts: cannot start the thread: {e}");
                    None
                }
            }
        }
        None => None,
    };
    // The skin builder's thread (ADR-0193); it ends once the update side drops its link.
    let mut builder_thread = None;
    let mut builder_shown = None;
    let mut profile_views = None;
    let builder_uploads = {
        let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
        let dropdown: crate::skin_builder::ProfileDropdown = Box::new(move |names| {
            let options = rows::profile_options(&localizer, names);
            DropdownView::new(Arc::clone(&registry), theme, &options)
        });
        let profiles: Arc<[String]> = state.rows().profiles().into();
        match crate::skin_builder::spawn(&TextureLoaderConfig::new(limits), profiles, dropdown) {
            Ok((link, uploads, shown, views, thread)) => {
                state = state.with_builder_link(link);
                builder_thread = Some(thread);
                builder_shown = Some(shown);
                profile_views = Some(views);
                Some(uploads)
            }
            Err(e) => {
                tracing::warn!("skin builder: cannot start the loader: {e}");
                None
            }
        }
    };
    // The skin's results screen images; it ends once the update side drops its link.
    let mut ranking_thread = None;
    let mut ranking_shown = None;
    let ranking_uploads = match crate::ranking_skin::spawn(&TextureLoaderConfig::new(limits)) {
        Ok((link, uploads, shown, thread)) => {
            state = state.with_ranking_link(link);
            ranking_thread = Some(thread);
            ranking_shown = Some(shown);
            Some(uploads)
        }
        Err(e) => {
            tracing::warn!("ranking skin: cannot start the loader: {e}");
            None
        }
    };
    // The settings panel's skin preview images; it ends once the update side drops its link.
    let mut preview_thread = None;
    let mut preview_shown = None;
    let preview_uploads = match crate::skin_preview::spawn(&TextureLoaderConfig::new(limits)) {
        Ok((link, uploads, shown, thread)) => {
            state = state.with_preview_link(link);
            preview_thread = Some(thread);
            preview_shown = Some(shown);
            Some(uploads)
        }
        Err(e) => {
            tracing::warn!("skin preview: cannot start the loader: {e}");
            None
        }
    };
    // Files dropped on the window are imported on a thread of their own (ADR-0169).
    // Held until the game ends: dropping it closes the channel of a second launch (ADR-0204).
    let mut _instance_listener = None;
    match crate::import::Importer::spawn() {
        Ok(importer) => {
            let (drops, mut callback, sender) = crate::import::drop_queue_with_sender();
            // Files that a second launch hands over join the drops (the update thread polls
            // them every tick), and the window comes to the front.
            let raise = window.raise_handle();
            let picked = sender.clone();
            _instance_listener = Dirs::detect().and_then(|dirs| {
                crate::instance::Listener::start(&dirs.data, sender, move || {
                    raise.request();
                })
            });
            // The layouts screen's Import picks a file, which joins the drops too.
            let picker = window.folder_dialog();
            state = state.with_layout_picker(Box::new(move || {
                let picked = picked.clone();
                picker.open_file(
                    None,
                    c"slamhud",
                    Box::new(move |pick| match pick {
                        slam_input::FolderPick::Chosen(path) => {
                            let _ = picked.send(path);
                        }
                        slam_input::FolderPick::Cancelled => {}
                        slam_input::FolderPick::Failed(e) => {
                            tracing::warn!("HUD layouts: no file dialog: {e}");
                        }
                    }),
                );
            }));
            let (chosen, images) = std::sync::mpsc::channel();
            let picker = window.folder_dialog();
            let (chosen_sound, sounds) = std::sync::mpsc::channel();
            let sound_picker = window.folder_dialog();
            state = state.with_sound_picker(
                Box::new(move || {
                    let chosen = chosen_sound.clone();
                    sound_picker.open_file(
                        None,
                        c"wav;ogg;mp3",
                        Box::new(move |pick| match pick {
                            slam_input::FolderPick::Chosen(path) => {
                                let _ = chosen.send(path);
                            }
                            slam_input::FolderPick::Cancelled => {}
                            slam_input::FolderPick::Failed(e) => {
                                tracing::warn!("menu sounds: no file dialog: {e}");
                            }
                        }),
                    );
                }),
                sounds,
            );
            state = state.with_image_picker(
                Box::new(move || {
                    let chosen = chosen.clone();
                    picker.open_file(
                        None,
                        c"png;jpg;jpeg",
                        Box::new(move |pick| match pick {
                            slam_input::FolderPick::Chosen(path) => {
                                let _ = chosen.send(path);
                            }
                            slam_input::FolderPick::Cancelled => {}
                            slam_input::FolderPick::Failed(e) => {
                                tracing::warn!("HUD editor: no file dialog: {e}");
                            }
                        }),
                    );
                }),
                images,
            );
            // Files from the command line wait in the queue as dropped ones (ADR-0197).
            for path in open {
                callback(path);
            }
            window.set_drop_callback(callback);
            state = state.with_imports(crate::import::Imports {
                drops,
                importer,
                replays: Dirs::detect().map(|dirs| dirs.replays()),
                hud_layouts: Dirs::detect().map(|dirs| dirs.hud_layouts()),
            });
        }
        Err(e) => tracing::warn!("import: cannot start the thread: {e}"),
    }
    // Looks for a newer version and downloads one when the player agrees (ADR-0185).
    if let Some(dirs) = Dirs::detect() {
        match crate::update::Updater::spawn(crate::update::Config::detect(dirs.data)) {
            Ok(updater) => state = state.with_updater(updater),
            Err(e) => tracing::warn!("update: cannot start the thread: {e}"),
        }
    }
    // Registers or removes the file associations off the update tick (ADR-0204); the thread
    // ends once the update side drops its link.
    match crate::file_assoc::FileAssocLink::spawn() {
        Ok(link) => state = state.with_file_assoc(link),
        Err(e) => tracing::warn!("file associations: cannot start the thread: {e}"),
    }
    // Joined when `run` returns, after the engine. Without the thread the settings screen
    // hides the display and resolution rows.
    let (display_views, _displays) = {
        let language = Arc::clone(&localizer);
        let (registry, localizer) = (Arc::clone(&registry), Arc::clone(&localizer));
        let make_views: crate::displays::MakeViews = Box::new(move |displays, lists| {
            Some(rows::display_views(
                &registry, theme, &localizer, displays, lists,
            ))
        });
        match crate::displays::spawn(make_views, Box::new(move || language.generation())) {
            Ok((sender, lists, views, thread)) => {
                state = state.with_displays(lists);
                window.set_displays_callback(Box::new(move |displays| {
                    // The thread outlives the window's events; a send fails only after it
                    // stopped, when nobody needs the list.
                    let _ = sender.send(displays);
                }));
                (
                    Some(ShownViews::new(views, rows::display_rows())),
                    Some(thread),
                )
            }
            Err(e) => {
                tracing::warn!("displays: cannot start the thread: {e}");
                (None, None)
            }
        }
    };
    // The play: a loader thread, scenes for the draw thread, the audio output.
    let play_loader = LoaderConfig {
        // The skin travels with each request; this is what the first one starts from.
        settings: {
            let options = live::play_options(&settings);
            PlaySettings {
                beatmap_skins: options.beatmap_skins,
                beatmap_colours: options.beatmap_colours,
                beatmap_hitsounds: options.beatmap_hitsounds,
                always_play_first_combo_break: options.always_play_first_combo_break,
                service: options.service,
                dim: options.dim,
                snaking: options.snaking(),
                hit_lighting: options.hit_lighting,
                combo_bursts: options.combo_bursts,
                key_overlay: options.key_overlay,
                hud_animations: options.hud_animations,
                cursor_trail: options.cursor_trail,
                cursor_size: options.cursor_size as f32,
                auto_cursor_size: options.auto_cursor_size,
                cursor_style: options.cursor_style,
                cursor_scheme: options.cursor_scheme,
                positional_hitsounds_level: options.positional_hitsounds_level,
                skin: options.skin,
                skin_profile: options.skin_profile,
                ..PlaySettings::default()
            }
        },
        limits,
        registry: Arc::clone(&registry),
        localizer: Arc::clone(&localizer),
        replays: Dirs::detect().map(|dirs| dirs.replays()),
        scores: Dirs::detect().map(|dirs| dirs.scores()),
        hud_layouts: Dirs::detect().map(|dirs| crate::hud_layouts::LayoutStore::in_data_dir(&dirs)),
        details: Some(state.details_sender()),
        previews: Some(state.previews_sender()),
    };
    // The layouts screen's pictures (ADR-0252); its thread ends once the update side drops
    // its link.
    let hud_pictures = match crate::hud_preview::spawn(LoaderConfig {
        replays: None,
        scores: Dirs::detect().map(|dirs| dirs.scores()),
        details: None,
        previews: None,
        ..play_loader.clone()
    }) {
        Ok((link, pictures)) => {
            state = state.with_hud_preview(link);
            Some(crate::hud_preview::Pictures::new(pictures))
        }
        Err(e) => {
            tracing::warn!("HUD previews: cannot start the thread: {e}");
            None
        }
    };
    let (loader, scene_trash, _loader) =
        crate::loader::spawn(play_loader).map_err(|e| e.to_string())?;
    let (scene_tx, scene_rx) = rtrb::RingBuffer::<(u64, PlayScene)>::new(2);
    let (preview_tx, preview_rx) = rtrb::RingBuffer::<MissPreview>::new(2);
    // Without an output the window still opens; the song select does not play.
    // The output thread owns the output from here on and closes it when it is dropped,
    // after the engine (ADR-0089). Without the thread there is no output.
    let (audio, output, device_views, output_thread) = match open_audio(&settings.audio) {
        Ok((audio, stream)) => {
            let opener = AppOpener {
                registry: Arc::clone(&registry),
                theme,
                localizer: Arc::clone(&localizer),
            };
            match output::spawn(opener, stream, settings.audio.clone()) {
                Ok((link, views, thread)) => (Some(audio), Some(link), Some(views), Some(thread)),
                Err(e) => {
                    tracing::warn!("audio: cannot start the output thread: {e}");
                    (None, None, None, None)
                }
            }
        }
        Err(e) => {
            tracing::warn!("audio: {e}");
            (None, None, None, None)
        }
    };
    // The FPS counter's audio figures, fed by the update thread across output switches.
    let audio_meter = Arc::<AudioMeter>::default();
    let host = audio.map(|audio| {
        let audio_rate = audio.sample_rate;
        PlayHost {
            audio_feed: AudioFeed::new(Arc::clone(&audio_meter)),
            audio,
            output,
            requested: settings.audio.clone(),
            switching: false,
            no_output: false,
            retired: None,
            track: None,
            menu_music: MenuMusic::default(),
            play_on_menu: false,
            selection: (None, 0),
            music_at: None,
            music_files: Arc::default(),
            player_ms: 0.0,
            preview_speed: None,
            ui_sounds: ui_sounds::UiSoundPlayer::new(
                audio_rate,
                Dirs::detect().map(|dirs| dirs.sounds()),
            ),
            loader,
            scenes: scene_tx,
            previews: preview_tx,
            win_key: window.win_key_block(),
            menu_shown: false,
            pending: Pending::Idle,
            game: None,
            last_play: Box::default(),
            last_until_ns: 0,
            retiring: None,
            track_reset: false,
            next_request: 0,
            play_requested: None,
            reskin: Reskin::Idle,
            points: [
                pixels_w as f32 / pixels_per_point,
                pixels_h as f32 / pixels_per_point,
            ],
            play_origin: [0.0; 2],
            input: PlayInput::new(&settings),
            localizer: Arc::clone(&localizer),
            intro_sounds: if intro_kind == IntroKind::Rifts {
                crate::menu_sounds::load_intro(settings.general.intro_voice, audio_rate).map(
                    |sample| {
                        sample
                            .inspect_err(|e| tracing::warn!("intro: no sound: {e}"))
                            .ok()
                            .flatten()
                            .map(Arc::new)
                    },
                )
            } else {
                [None, None]
            },
            intro_voices: [VoiceId::NONE; 2],
            first_track: None,
            goodbye: settings
                .general
                .intro_voice
                .then(|| crate::menu_sounds::load_goodbye(audio_rate))
                .and_then(|sample| {
                    sample
                        .inspect_err(|e| tracing::warn!("exit: no voice: {e}"))
                        .ok()
                })
                .map(Arc::new),
            pause_menu: (
                settings.gameplay.pause_menu_style,
                settings.gameplay.pause_menu_scale,
                settings.general.colour_scheme,
            ),
            effects: settings.general.effects,
            reskin_now: settings.skin.apply_in_play == crate::settings::model::ReskinTiming::Now,
            hold_ns: hold_ns(&settings),
            restart_animation: settings.gameplay.restart_animation,
            practice: settings.gameplay.practice,
        }
    });

    let exited = Arc::new(AtomicBool::new(false));
    let scale_for_cursor = scale.clone();
    let scale_for_parallax = scale.clone();
    // The window opens on the menu: it starts at the menu's rate.
    let menu_rate = settings.frame.menu_draw.to_limiter();
    let draw_rate = DrawRateControl::new();
    let update_rate = UpdateRateControl::new();
    let counters = Arc::<slam_engine::EngineCounters>::default();
    // The saver thread ends once the draw side drops its grabber.
    let (screenshots, screenshot_saver) =
        match Dirs::detect().map(|dirs| crate::screenshots::start(dirs.screenshots())) {
            Some(Ok((link, grabber, thread))) => {
                state = state.with_screenshots(link);
                (Some(grabber), Some(thread))
            }
            Some(Err(e)) => {
                tracing::warn!("screenshots: cannot start the thread: {e}");
                (None, None)
            }
            None => (None, None),
        };
    let (tour, camera) = crate::tour::Tour::from_env().unzip();
    let shell = Shell {
        state,
        tour,
        counters: Arc::clone(&counters),
        tour_events: Vec::new(),
        discord: crate::discord::Discord::spawn(),
        host,
        surface: Arc::clone(&surface_size),
        layout_size: initial_size,
        scale,
        pixels_per_point,
        exited: Arc::clone(&exited),
        close: window.defer_close(),
        leaving_since: None,
        goodbye_until: None,
        text_input: window.text_input(),
        side_filtered: Vec::with_capacity(SIDE_FILTER_CAPACITY),
        scaling: Default::default(),
        pointer: None,
        origins_moved: [false; 2],
        area_events: Vec::with_capacity(SIDE_FILTER_CAPACITY),
        play_events: Vec::with_capacity(SIDE_FILTER_CAPACITY),
        area_origin: [0.0; 2],
        play_origin: [0.0; 2],
        laid_out_for: None,
        mouse: {
            let mouse = window.mouse_settings();
            mouse.set_relative(settings.input.high_precision_mouse);
            mouse.set_sensitivity(settings.input.sensitivity);
            mouse
        },
        window: {
            let handle = window.window_settings();
            handle.set_minimise_on_focus_loss(settings.window.minimise_on_focus_loss);
            handle
        },
        window_sent: settings.window.state(),
        position_sent: settings.window.windowed_position,
        window_save_at: None,
        os_cursor: window.cursor_visibility(),
        draw_rate: draw_rate.clone(),
        rate_switch: DrawRateSwitch::new(menu_rate),
        update_rate: AppliedUpdateRate::new(update_rate.clone(), settings.frame.update_hz),
        ui_scale: ScaleMotion::new(settings.general.menu_scale),
        saver,
        language: language::AppliedLanguage::new(
            Arc::clone(&localizer),
            settings.general.language.clone(),
            language_link,
            theme,
            settings.gameplay.rules,
        ),
    };
    let draw = View {
        camera,
        screenshots,
        surface: Some(surface),
        resources: None,
        theme,
        glyphs,
        menu,
        song_select,
        results,
        settings: settings_view,
        skin_views,
        display_views,
        device_views,
        shapes: ShapeBatch::with_capacity(MAX_SHAPES),
        text: SpriteBatch::with_capacity(MAX_GLYPH_SPRITES),
        intro: intro_view,
        intro_seen: false,
        outlines: SpriteBatch::with_capacity(MAX_INTRO_OUTLINES),
        shown,
        scenes: Some(scene_rx),
        scene: None,
        previews: Some(preview_rx),
        preview: None,
        preview_still: None,
        incoming: None,
        leaving: None,
        scene_shown: false,
        scene_reveal: SceneReveal::default(),
        scene_trash: Some(scene_trash),
        surface_size,
        fps: FpsOverlay::with_view(
            FpsSource::new(
                Arc::clone(&counters),
                update_rate.clone(),
                draw_rate.clone(),
            )
            .with_input(Arc::clone(window.counters()))
            .with_audio_meter(audio_meter),
            fps_view,
        ),
        volume: volume_view,
        toast: toast_view,
        skin_osd: skin_osd_view,
        key_hints: key_hints_view,
        toolbar: toolbar_view,
        loader: loader_view,
        builder: builder_view,
        hud_layouts: hud_layouts_view,
        hud_editor: hud_editor_view,
        hud_pictures,
        layout_views,
        builder_textures: crate::skin_builder::BuilderTextures::new(builder_uploads, builder_shown),
        profile_views,
        languages: language_views,
        swap: LanguageSwap::default(),
        shown_language: localizer.language().to_string(),
        text_refresh: None,
        backgrounds,
        thumb_shown,
        menu_cursor: crate::menu_cursor::MenuCursorView::new(
            window.pointer(),
            scale_for_cursor,
            cursor_uploads,
        )
        .with_shown_opt(cursor_shown),
        ranking: crate::ranking_skin::RankingView::new(ranking_uploads, ranking_shown),
        skin_preview: crate::skin_preview::PreviewView::new(preview_uploads, preview_shown),
        parallax: crate::parallax::Parallax::new(window.pointer(), scale_for_parallax),
        _quit: crate::bench::QuitOnDrop(window.quit_handle()),
    };
    let (mut sink, source) = event_ring(1024);
    let engine = Engine::spawn_shared(
        EngineConfig {
            update_hz: settings.frame.update_hz,
            draw: menu_rate,
            ..EngineConfig::default()
        },
        shell,
        draw,
        ShellSnapshot::default(),
        source,
        EngineShared {
            counters,
            update_rate,
            draw_rate,
        },
    )
    .map_err(|e| e.to_string())?;
    sink.set_notify(engine.waker().as_notify());

    // The update thread must not take the window's lock: a watcher closes the window
    // once the menu quits, or once an engine thread is gone (a panic, resumed by
    // `shutdown` below and shown in the error dialog, ADR-0143).
    let closed = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (quit, exited, ended, closed) = (
            window.quit_handle(),
            Arc::clone(&exited),
            engine.ended(),
            Arc::clone(&closed),
        );
        std::thread::spawn(move || {
            while !closed.load(Ordering::Relaxed) {
                let quit_wanted = exited.load(Ordering::Relaxed) || ended.load(Ordering::Acquire);
                // A full event queue refuses the request: try again.
                if quit_wanted && quit.request() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })
    };
    let mut mapper = TickMapper::new(now_ns, sdl_ticks_ns);
    let ran = window.run(&mut sink, &mut mapper);
    closed.store(true, Ordering::Relaxed);
    let _ = watcher.join();
    // Not kept waiting by a thread that may not answer.
    if window.closed_at_once() {
        window.hide();
    }

    let slam_engine::Stopped {
        update: mut shell,
        draw,
        ..
    } = engine.shutdown();
    // First of all: nothing that comes after may cost the player their changes.
    // A place the window was given just before closing waits no longer.
    if shell.window_save_at.take().is_some() {
        shell.state.save_settings();
    }
    // Neither does a volume the overlay changed before it hid (ADR-0145).
    if shell.state.take_volume_unsaved() {
        shell.state.save_settings();
    }
    // Closing the window saves, as leaving the settings screen does.
    shell.state.commit_editing();
    if let Some(mut link) = shell.saver.take() {
        let deadline = Instant::now() + Duration::from_secs(1);
        while let Some(request) = shell.state.take_save_request() {
            if let Err(request) = link.request(request) {
                shell.state.requeue_save_request(request);
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    // Keep an unsent history revision (including a change on the exit tick). Queued
    // revisions finish on the saver first, so an older write cannot replace this one.
    shell.state.finish_notification_removals(0, true);
    let notification_save = shell.state.notifications.history.take_save();
    if let Some(thread) = saver_thread {
        thread.finish();
    }
    if let Some((path, bytes)) = notification_save
        && let Err(e) = crate::atomic_file::write(&path, &bytes)
    {
        tracing::warn!("{}: not saved: {e}", path.display());
    }
    // The surface goes before the window; what it ended in dissolves over the desktop.
    let mut draw = draw;
    if let Some(surface) = draw.surface.take()
        && shell.leaving_since.is_some()
    {
        surface.farewell(&mut window);
    }
    drop(draw);
    // Gone while the voice finishes and the threads end.
    window.hide();
    // The grabber went with the view: the saver finishes the PNG it writes and ends.
    if let Some(thread) = screenshot_saver {
        let _ = thread.join();
    }
    // A play still on: its sounds stop before the output closes.
    if let Some(host) = &mut shell.host
        && let Some(game) = &mut host.game
    {
        let deadline = Instant::now() + Duration::from_secs(1);
        while !game.session.stop_sounds(&mut host.audio.mixer) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    // The voice finishes its sentence.
    if let Some(until) = shell.goodbye_until
        && !window.closed_at_once()
    {
        std::thread::sleep(until.saturating_duration_since(Instant::now()));
    }
    drop(output_thread);
    // After the engine: the update thread no longer asks it for anything.
    drop(thumb_worker);
    // Dropping the update state dropped the cursor link, which ends the loader thread.
    drop(shell);
    if let Some(thread) = cursor_thread {
        let _ = thread.join();
    }
    if let Some(thread) = ranking_thread {
        let _ = thread.join();
    }
    if let Some(thread) = preview_thread {
        let _ = thread.join();
    }
    if let Some(thread) = builder_thread {
        let _ = thread.join();
    }
    drop(window);
    // An install asked for the new build to start.
    crate::update::relaunch_if_requested(crate::update::Target::detect().as_ref());
    ran.map_err(|e| e.to_string())
}

#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod tests;

/// The hold of quick retry and quick exit the settings ask for, in nanoseconds.
fn hold_ns(settings: &Settings) -> u64 {
    (settings.gameplay.hold_to_confirm_ms.max(0.0) * 1e6) as u64
}
