//! Switching the interface language without a restart (ADR-0091): the update thread switches
//! the shared [`Localizer`] and asks the `slam-language` thread for the screens' views laid
//! out again; the draw thread swaps them in and hands the old ones back to be freed there.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use slam_play::FpsView;
use slam_text::FontRegistry;
use slam_ui::i18n::{FALLBACK_LANGUAGE, Localizer};
use slam_ui::menu::{MenuLabels, MenuView};
use slam_ui::results::{ResultsLabels, ResultsView, StatKind};
use slam_ui::settings_screen::SettingsView;
use slam_ui::song_select::{DetailLabels, SongSelectLabels, SongSelectView};
use slam_ui::theme::Theme;
use slam_ui::volume::{Meter, VolumeLabels, VolumeView};

use super::rows::Rows;
use super::{mod_columns, mod_settings, results_label_key};
use crate::settings::Settings;
use slam_osu::RulesProfile;

/// How long the thread sleeps between polls: a switch shows within this.
const POLL: Duration = Duration::from_millis(10);
/// Requests and view sets in flight; a newer request replaces the older ones.
const RING: usize = 2;

/// The draw thread's views of every screen whose texts are laid out once.
pub struct InterfaceViews {
    pub menu: MenuView,
    pub song_select: SongSelectView,
    pub results: ResultsView,
    pub settings: SettingsView,
    pub fps: FpsView,
    /// The volume overlay (ADR-0145).
    pub volume: VolumeView,
    /// The replay toast (ADR-0154).
    pub toast: slam_ui::toast::ToastView,
    /// The window of a skin change.
    pub skin_osd: slam_ui::skin_osd::SkinOsdView,
    /// The line of key hints.
    pub key_hints: slam_ui::key_hints::KeyHintsView,
    /// The menus' toolbar (ADR-0168).
    pub toolbar: slam_ui::toolbar::ToolbarView,
    /// The screen before play (ADR-0190).
    pub loader: slam_ui::player_loader::PlayerLoaderView,
    /// The skin builder (ADR-0193).
    pub builder: slam_ui::skin_builder::SkinBuilderView,
    /// The HUD layouts screen (ADR-0195).
    pub hud_layouts: slam_ui::hud_screen::HudScreenView,
    pub hud_editor: slam_ui::hud_editor::EditorView,
    /// The results layouts' pictures (ADR-0301). Boxed: it is large, and the views are
    /// moved about on small stacks.
    pub results_picture: Box<slam_ui::results::picture::BoardPicture>,
    /// The pictures of the layouts of stable's components (ADR-0303), in the skin's look.
    pub stable_picture: Box<slam_ui::results::picture::StablePicture>,
    /// The theme they were laid out with: the draw side's from the swap on.
    pub theme: Theme,
    /// The switch ([`AppliedLanguage::switches`]) they were laid out for.
    pub switch: u64,
    /// The language they were laid out in: a swap in another one fades the texts in again
    /// (ADR-0210).
    pub language: String,
}

/// The local year now.
fn current_year() -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let day = crate::local_time::day_at(now);
    // Close enough for choosing whether a date shows its year.
    crate::local_time::format_seconds(day * 86_400)
        .split('-')
        .next()
        .and_then(|year| year.parse().ok())
        .unwrap_or(1970)
}

/// The beatmap card's texts in `localizer`'s language: the draw side lays them out and the
/// update thread measures the chips' rows from them (ADR-0237).
pub fn detail_labels(localizer: &Localizer) -> DetailLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    DetailLabels {
        guest: text("player-guest"),
        mapped_by: text("song-select-details-mapped-by"),
        tab_local: text("song-select-tab-local"),
        tab_replays: text("song-select-tab-replays"),
        length: text("song-select-details-length"),
        bpm: text("song-select-details-bpm"),
        circles: text("song-select-details-circles"),
        sliders: text("song-select-details-sliders"),
        spinners: text("song-select-details-spinners"),
        circle_size: text("song-select-details-circle-size"),
        approach_rate: text("song-select-details-approach-rate"),
        overall_difficulty: text("song-select-details-overall-difficulty"),
        drain_rate: text("song-select-details-drain-rate"),
        scores: text("song-select-scores"),
        no_scores: text("song-select-no-scores"),
        accuracy: text("song-select-score-accuracy"),
        combo: text("song-select-score-combo"),
        unstable_rate: text("song-select-score-unstable-rate"),
        misses: text("song-select-score-misses"),
        speed: text("song-select-score-speed"),
        use_mods: text("song-select-score-use-mods"),
        show_file: text("song-select-score-show-file"),
        pp_suffix: text("song-select-pp-suffix"),
        months: std::array::from_fn(|i| text(&format!("month-short-{}", i + 1))),
        months_long: std::array::from_fn(|i| text(&format!("month-long-{}", i + 1))),
        current_year: current_year(),
    }
}

/// The filter row's texts in `localizer`'s language: the draw side lays them out and the
/// update thread measures the boxes from them (ADR-0237).
pub fn filter_labels(localizer: &Localizer) -> slam_ui::song_select::FilterLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    slam_ui::song_select::FilterLabels {
        sort: text("song-select-filter-sort"),
        group: text("song-select-filter-group"),
        sort_modes: [
            text("song-select-sort-artist"),
            text("song-select-sort-title"),
            text("song-select-sort-mapper"),
            text("song-select-sort-stars"),
        ],
        group_modes: [
            text("song-select-group-none"),
            text("song-select-group-artist"),
            text("song-select-group-stars"),
        ],
        all_beatmaps: text("song-select-collection-all"),
        stars_top: text("song-select-filter-stars-top"),
        ..Default::default()
    }
    .with_set_forms(|count| {
        let mut args = slam_ui::i18n::FluentArgs::new();
        args.set("count", count);
        args.set("shown", slam_ui::song_select::COUNT_MARK.to_string());
        localizer
            .format("song-select-sets-count", Some(&args))
            .into_owned()
    })
}

/// The mod select panel's own texts (ADR-0242).
pub fn mod_panel_labels(localizer: &Localizer) -> slam_ui::song_select::ModPanelLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    slam_ui::song_select::ModPanelLabels {
        search_placeholder: text("song-select-mods-search"),
        presets: text("song-select-mods-presets"),
        save_preset: text("song-select-mods-save-preset"),
        deselect_all: text("song-select-mods-deselect-all"),
        deselect_key: text("song-select-mods-deselect-key"),
        random: text("song-select-mods-random"),
        incompatible: text("song-select-mods-incompatible"),
        not_with: text("song-select-mods-not-with"),
        skin_missing: text("song-select-mods-skin-missing"),
        form_title: text("song-select-mods-form-title"),
        form_name: text("song-select-mods-form-name"),
        form_mods: text("song-select-mods-form-mods"),
        form_skin: text("song-select-mods-form-skin"),
        form_keep: text("song-select-mods-form-keep"),
        form_current: text("song-select-mods-form-current"),
        form_default_skin: text("song-select-mods-form-default-skin"),
        form_cancel: text("song-select-mods-form-cancel"),
        form_save: text("song-select-mods-form-save"),
        form_edit_title: text("song-select-mods-form-edit-title"),
        menu: [
            text("song-select-mods-menu-edit"),
            text("song-select-mods-menu-remove-skin"),
            text("song-select-mods-menu-update"),
            text("song-select-mods-menu-delete"),
        ],
        effect: [
            text("song-select-mods-effect-stars"),
            text("song-select-mods-effect-ar-od"),
            text("song-select-mods-effect-cs-hp"),
            text("song-select-mods-effect-bpm-length"),
            text("song-select-mods-effect-score"),
        ],
        // Key names stay as the keys show them.
        hint_keys: ["Q\u{2026}P", "A\u{2026}L", "Z\u{2026}M"].map(str::to_owned),
        hint_toggle: text("song-select-mods-hint-toggle"),
        hint_close_key: "Esc".to_owned(),
        hint_close: text("song-select-mods-hint-close"),
    }
}

/// The song select's texts in the localizer's language, for the columns of
/// `settings`' rules. Allocates.
pub fn song_select_labels(localizer: &Localizer, settings: &Settings) -> SongSelectLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    SongSelectLabels {
        no_folder: text("song-select-no-folder"),
        failed: text("song-select-failed"),
        loading: text("song-select-loading"),
        empty: text("song-select-empty"),
        choose_folder: text("song-select-choose-folder"),
        no_audio: text("song-select-no-audio"),
        footer_back: text("song-select-footer-back"),
        footer_pin: text("song-select-footer-pin"),
        footer_reset: text("song-select-footer-reset"),
        footer_random: text("song-select-footer-random"),
        footer_options: text("song-select-footer-options"),
        key_hints: song_select_keys(settings).map(|combo| {
            combo
                .map(crate::settings::keys::combo_name)
                .unwrap_or_default()
        }),
        pp_suffix: text("song-select-pp-suffix"),
        search_placeholder: text("song-select-search-placeholder"),
        search_no_matches: text("song-select-search-no-matches"),
        mods_title: text("song-select-mods-title"),
        mods_hint: text("song-select-mods-hint"),
        mods_multiplier: text("song-select-mods-multiplier"),
        mods_customise: text("song-select-mods-customise"),
        setting_texts: mod_settings::TEXT_KEYS
            .iter()
            .map(|key| (*key, text(key)))
            .collect(),
        mod_column_titles: [
            text("song-select-mods-reduction"),
            text("song-select-mods-increase"),
            text("song-select-mods-automation"),
            text("song-select-mods-conversion"),
            text("song-select-mods-fun"),
            text("song-select-mods-system"),
        ],
        details: detail_labels(localizer),
        mod_texts: mod_columns(settings.gameplay.rules).map(|column| {
            column
                .iter()
                .map(|acronym| {
                    let lower = acronym.to_ascii_lowercase();
                    let of = |kind: &str| text(&format!("song-select-mods-{kind}-{lower}"));
                    slam_ui::song_select::ModTexts {
                        name: of("name"),
                        description: of("desc"),
                        short: of("short"),
                    }
                })
                .collect()
        }),
        mod_columns: mod_columns(settings.gameplay.rules),
        mod_panel: mod_panel_labels(localizer),
        filters: filter_labels(localizer),
    }
}

/// The song select's keys of Mods, Random and Options, as the player bound them.
pub fn song_select_keys(settings: &Settings) -> [Option<crate::settings::Combo>; 3] {
    use crate::settings::KeySlot;
    [
        KeySlot::ToggleMods,
        KeySlot::RandomBeatmap,
        KeySlot::BeatmapOptions,
    ]
    .map(|slot| settings.key(slot))
}

/// Lays out every screen's texts in the localizer's language: the settings screen shows
/// `rows` and `settings`. Allocates and takes milliseconds: call it off the hot paths.
pub fn interface_views(
    registry: &Arc<FontRegistry>,
    theme: Theme,
    localizer: &Localizer,
    rows: &Rows,
    settings: &Settings,
) -> InterfaceViews {
    let text = |key: &str| localizer.format(key, None).into_owned();
    let menu = MenuLabels {
        title: text("menu-title"),
        idle_hint: text("menu-idle-hint"),
        links: [
            (
                text("menu-links-site"),
                shown_address(crate::feedback::SITE_URL),
            ),
            (
                text("menu-links-github"),
                shown_address(crate::feedback::REPO_URL),
            ),
            (text("menu-links-support"), text("menu-links-support-note")),
        ],
        exit_hold: text("menu-exit-hold"),
        exit_release: text("menu-exit-release"),
        buttons: [
            text("menu-play-button"),
            text("menu-settings-button"),
            text("menu-exit-button"),
            text("menu-skins-button"),
        ],
    };
    let song_select = song_select_labels(localizer, settings);
    let results = ResultsLabels {
        score: text("results-score-title"),
        accuracy: text("results-accuracy-title"),
        max_combo: text("results-max-combo-title"),
        mods: text("results-mods-title"),
        no_mods: text("results-no-mods"),
        average_hit_error: text("results-average-hit-error-title"),
        unstable_rate: text("results-unstable-rate-title"),
        not_available: text("results-not-available"),
        stats: StatKind::ALL.map(|kind| text(results_label_key(kind))),
        retry: text("results-retry-button"),
        back: text("results-back-button"),
        hint: text("results-hint"),
        details_title: text("results-details-title"),
        board: board_labels(localizer),
        browser: browser_labels(localizer),
    };
    let fps = crate::play::scene::hud_labels(localizer).fps;
    InterfaceViews {
        menu: MenuView::new(Arc::clone(registry), theme, &menu),
        song_select: SongSelectView::new(Arc::clone(registry), theme, &song_select),
        results: ResultsView::new(Arc::clone(registry), theme, &results),
        settings: SettingsView::new(
            Arc::clone(registry),
            theme,
            &rows.specs(settings),
            &rows.labels(localizer),
        ),
        fps: FpsView::new(Arc::clone(registry), &fps),
        volume: VolumeView::new(Arc::clone(registry), theme, &volume_labels(localizer)),
        toast: slam_ui::toast::ToastView::new(
            Arc::clone(registry),
            theme,
            &slam_ui::toast::ToastLabels {
                entries: crate::import::toast_keys()
                    .iter()
                    .map(|(title, hint)| slam_ui::toast::ToastEntry {
                        title: localizer.format(title, None).into_owned(),
                        hint: hint
                            .map(|hint| localizer.format(hint, None).into_owned())
                            .unwrap_or_default(),
                    })
                    .collect(),
                action: text("toast-show-in-folder"),
            },
        ),
        toolbar: slam_ui::toolbar::ToolbarView::new(
            Arc::clone(registry),
            theme,
            &slam_ui::toolbar::ToolbarLabels {
                settings: text("toolbar-settings"),
                home: text("toolbar-home"),
                player: text("toolbar-player"),
                nothing_playing: text("player-nothing-playing"),
                pinned: text("toolbar-pinned"),
                edit_pins: text("toolbar-edit-pins"),
                notifications: text("toolbar-notifications"),
                source_menu: text("player-source-menu-music"),
                value_on: text("toolbar-value-on"),
                value_off: text("toolbar-value-off"),
                panel: slam_ui::toolbar::PanelLabels::from_localizer(localizer),
            },
        ),
        skin_osd: slam_ui::skin_osd::SkinOsdView::new(Arc::clone(registry), theme),
        key_hints: slam_ui::key_hints::KeyHintsView::new(Arc::clone(registry), theme, localizer),
        loader: slam_ui::player_loader::PlayerLoaderView::new(
            Arc::clone(registry),
            theme,
            &slam_ui::player_loader::LoaderLabels {
                groups: [
                    text("player-loader-group-visual"),
                    text("player-loader-group-audio"),
                    text("player-loader-group-offset"),
                    text("player-loader-group-input"),
                ],
                hint_before: text("player-loader-hint-before"),
                hint_key: text("player-loader-hint-key"),
                hint_after: text("player-loader-hint-after"),
                held: text("player-loader-held"),
                back: text("player-loader-back"),
                beatmap_offset: text("player-loader-beatmap-offset"),
                offset_unit: text("settings-unit-ms"),
                stable_visual: text("player-loader-stable-visual"),
                stable_settings: text("player-loader-stable-settings"),
                stable_options: text("player-loader-stable-options"),
                stable_toggles: [
                    text("player-loader-stable-storyboard"),
                    text("player-loader-stable-ignore-skin"),
                    text("player-loader-stable-ignore-hitsounds"),
                    text("player-loader-stable-video"),
                ],
                stats: [
                    text("song-select-details-circle-size"),
                    text("song-select-details-approach-rate"),
                    text("song-select-details-overall-difficulty"),
                    text("song-select-details-drain-rate"),
                ],
            },
        ),
        builder: slam_ui::skin_builder::SkinBuilderView::new(
            Arc::clone(registry),
            theme,
            &slam_ui::skin_builder::BuilderLabels::from_localizer(localizer),
        ),
        hud_layouts: slam_ui::hud_screen::HudScreenView::new(
            Arc::clone(registry),
            theme,
            &slam_ui::hud_screen::HudScreenLabels::from_localizer(localizer),
        ),
        hud_editor: slam_ui::hud_editor::EditorView::new(
            Arc::clone(registry),
            theme,
            &slam_ui::hud_editor::EditorLabels::from_localizer(localizer),
        ),
        results_picture: results_picture(registry, theme, localizer),
        stable_picture: stable_picture(registry, theme, &results),
        theme,
        switch: 0,
        language: localizer.language().to_string(),
    }
}

/// The results layouts' pictures (ADR-0301), made in a frame of their own: large, they
/// would otherwise sit on the stack of [`interface_views`] while it builds the rest.
#[inline(never)]
fn results_picture(
    registry: &Arc<FontRegistry>,
    theme: Theme,
    localizer: &Localizer,
) -> Box<slam_ui::results::picture::BoardPicture> {
    Box::new(slam_ui::results::picture::BoardPicture::new(
        Arc::clone(registry),
        theme,
        board_labels(localizer),
    ))
}

/// The pictures of stable's look (ADR-0303), made in a frame of their own: a whole results
/// view.
#[inline(never)]
fn stable_picture(
    registry: &Arc<FontRegistry>,
    theme: Theme,
    labels: &slam_ui::results::ResultsLabels,
) -> Box<slam_ui::results::picture::StablePicture> {
    let view = || Box::new(ResultsView::new(Arc::clone(registry), theme, labels));
    Box::new(slam_ui::results::picture::StablePicture::new(view()).with_thumbnails(view()))
}

/// The volume overlay's texts in the localizer's language (ADR-0145).
pub fn volume_labels(localizer: &Localizer) -> VolumeLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    VolumeLabels {
        meters: Meter::ALL.map(|m| text(m.label_key())),
        pill_meters: [
            "volume-pill-hitsounds",
            "volume-pill-effects",
            "volume-pill-master",
            "volume-pill-music",
        ]
        .map(text),
        max: text("volume-meter-max"),
        muted: text("volume-meter-muted"),
    }
}

impl InterfaceViews {
    /// Lays every screen out for a `width` × `height` window ahead of its first frame there.
    /// Allocates: call it off the hot paths.
    fn lay_out_for(&mut self, width: f32, height: f32) {
        self.menu.lay_out_for(width, height);
        self.song_select.lay_out_for(width, height);
        self.results.lay_out_for(width, height);
        self.settings.lay_out_for_panel(width, height);
        self.volume.lay_out_for(width, height);
        self.toast.lay_out_for(width, height);
        self.toolbar.lay_out_for(width, height);
    }
}

/// Moves the dropdowns of `rows` from `old` to `new`, which replaces it, and gives `old`
/// those of `new`: lists that came after `new` was laid out stay shown, with as many
/// options as the update thread's rows (ADR-0091). Does not allocate.
pub fn carry_dropdowns(old: &mut SettingsView, new: &mut SettingsView, rows: &[usize]) {
    for &row in rows {
        if let Some(view) = old.dropdown_mut(row) {
            new.swap_dropdown(row, view);
        }
    }
}

/// Views numbered by the switch they were laid out for.
pub trait Numbered {
    fn switch(&self) -> u64;
}

impl Numbered for Box<InterfaceViews> {
    fn switch(&self) -> u64 {
        self.switch
    }
}

/// Keeps the screen visible until the background thread has prepared the views for the
/// latest snapshot (ADR-0223). Neither switching nor returning old views allocates here.
pub struct LanguageSwap<V> {
    held: Option<V>,
    seen: u64,
    shown: u64,
}

impl<V: Numbered> Default for LanguageSwap<V> {
    fn default() -> Self {
        Self {
            held: None,
            seen: 0,
            shown: 0,
        }
    }
}

impl<V: Numbered> LanguageSwap<V> {
    pub fn receive(&mut self, switch: u64, arrived: Option<V>) -> Option<V> {
        self.seen = self.seen.max(switch);
        let views = arrived?;
        let generation = views.switch();
        if generation < self.seen
            || generation <= self.shown
            || self
                .held
                .as_ref()
                .is_some_and(|held| held.switch() >= generation)
        {
            return Some(views);
        }
        self.held.replace(views)
    }

    /// The switch of the views on show.
    pub fn shown(&self) -> u64 {
        self.shown
    }

    pub fn take(&mut self, ready: impl FnOnce(&V) -> bool) -> Option<V> {
        let held = self.held.as_ref()?;
        if held.switch() != self.seen || !ready(held) {
            return None;
        }
        let views = self.held.take()?;
        self.shown = views.switch();
        Some(views)
    }
}

/// What the views are laid out from: the settings screen's options and values.
pub struct Rebuild {
    pub rows: Rows,
    pub settings: Settings,
    /// The theme to lay the views out with (ADR-0117, ADR-0118).
    pub theme: Theme,
    /// Numbers the switch, from 1.
    pub switch: u64,
}

/// The update thread's end: asks for views in the language just switched to.
pub struct LanguageLink {
    requests: rtrb::Producer<Box<Rebuild>>,
}

impl LanguageLink {
    /// Queues `rebuild`; gives it back when the ring is full, to try again next tick.
    /// Does not allocate.
    pub fn request(&mut self, rebuild: Box<Rebuild>) -> Result<(), Box<Rebuild>> {
        self.requests.push(rebuild).map_err(|e| match e {
            rtrb::PushError::Full(rebuild) => rebuild,
        })
    }
}

/// The draw thread's end: views in, old views back.
pub struct LanguageViews {
    views: rtrb::Consumer<Box<InterfaceViews>>,
    old: rtrb::Producer<Box<InterfaceViews>>,
}

impl LanguageViews {
    /// The newest views, if any arrived; older ones still queued go straight back.
    /// Does not allocate.
    pub fn take(&mut self) -> Option<Box<InterfaceViews>> {
        let mut newest = None;
        while let Ok(views) = self.views.pop() {
            if let Some(older) = newest.replace(views) {
                self.give_back(older);
            }
        }
        newest
    }

    /// Hands `views` to the thread to free. Does not allocate; with the ring full (the
    /// thread stopped) they are kept rather than freed here.
    pub fn give_back(&mut self, views: Box<InterfaceViews>) {
        if let Err(rtrb::PushError::Full(views)) = self.old.push(views) {
            // The draw thread must not free: they leak, until the process exits.
            std::mem::forget(views);
        }
    }
}

/// The `slam-language` thread; stops and joins on drop.
pub struct LanguageThread {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for LanguageThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The rings between the threads, without a thread: the thread's ends come back for tests.
#[allow(clippy::type_complexity)]
fn rings() -> (
    LanguageLink,
    LanguageViews,
    (
        rtrb::Consumer<Box<Rebuild>>,
        rtrb::Producer<Box<InterfaceViews>>,
        rtrb::Consumer<Box<InterfaceViews>>,
    ),
) {
    let (requests, requests_rx) = rtrb::RingBuffer::new(RING);
    let (views_tx, views) = rtrb::RingBuffer::new(RING);
    // Room for every set the draw thread may hold back at once.
    let (old, old_rx) = rtrb::RingBuffer::new(RING * 2);
    (
        LanguageLink { requests },
        LanguageViews { views, old },
        (requests_rx, views_tx, old_rx),
    )
}

/// The `slam-language` thread's stack: the views take a few hundred kilobytes, and a debug
/// build's copies of them while they are made outgrow the default 2 MiB on Windows.
const LANGUAGE_STACK: usize = 16 << 20;

/// Starts the `slam-language` thread, laying out views with `registry` in the language of
/// `localizer` at the time each request is taken, for the window size in `surface` (packed
/// as [`crate::play::pack_size`]).
pub fn spawn(
    registry: Arc<FontRegistry>,
    localizer: Arc<Localizer>,
    surface: Arc<AtomicU64>,
) -> std::io::Result<(LanguageLink, LanguageViews, LanguageThread)> {
    let (link, views, (mut requests, mut out, mut old)) = rings();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("slam-language".to_owned())
        .stack_size(LANGUAGE_STACK)
        .spawn(move || {
            let mut waiting: Option<Box<Rebuild>> = None;
            while !flag.load(Ordering::Relaxed) {
                while old.pop().is_ok() {}
                while let Ok(rebuild) = requests.pop() {
                    waiting = Some(rebuild);
                }
                if out.slots() > 0
                    && let Some(rebuild) = waiting.take()
                {
                    let mut views = interface_views(
                        &registry,
                        rebuild.theme,
                        &localizer,
                        &rebuild.rows,
                        &rebuild.settings,
                    );
                    let (width, height) = crate::play::unpack_size(surface.load(Ordering::Relaxed));
                    // A minimised window reports 0×0: the views lay out when it comes back.
                    if width != 0 && height != 0 {
                        views.lay_out_for(width as f32, height as f32);
                    }
                    views.switch = rebuild.switch;
                    // A slot is free and this thread is the only producer.
                    let _ = out.push(Box::new(views));
                    continue;
                }
                std::thread::sleep(POLL);
            }
        })?;
    Ok((
        link,
        views,
        LanguageThread {
            stop,
            thread: Some(thread),
        },
    ))
}

/// The language applied to the shared localizer, on the update thread.
pub struct AppliedLanguage {
    localizer: Arc<Localizer>,
    /// `general.language` as last applied.
    applied: Option<String>,
    link: Option<LanguageLink>,
    /// A request the full ring refused, sent again next tick.
    pending: Option<Box<Rebuild>>,
    /// Switches that asked for views so far.
    switches: u64,
    /// The interface theme (colour scheme, menu scale) the views were last asked with.
    theme: Theme,
    /// The rules profile the views were last asked with: it decides the mod panel's tiles.
    rules: RulesProfile,
    /// The song select's keys the views were last asked with, the footer's chips show
    /// them; `None` before the first settings, which the first views were made with.
    keys: Option<[Option<crate::settings::Combo>; 3]>,
}

impl AppliedLanguage {
    /// `localizer` already has `applied` active; `link` reaches the `slam-language` thread
    /// (`None` without it: the language still switches for texts formatted on use).
    pub fn new(
        localizer: Arc<Localizer>,
        applied: Option<String>,
        link: Option<LanguageLink>,
        theme: Theme,
        rules: RulesProfile,
    ) -> AppliedLanguage {
        AppliedLanguage {
            localizer,
            applied,
            link,
            pending: None,
            switches: 0,
            theme,
            rules,
            keys: None,
        }
    }

    /// Whether a thread lays views out again: without one, nothing the draw side shows
    /// changes with the language or theme.
    pub fn lays_out_views(&self) -> bool {
        self.link.is_some()
    }

    /// How many switches asked for views so far; the views carry the number of theirs.
    pub fn switches(&self) -> u64 {
        self.switches
    }

    /// Switches the localizer when `settings` (with the settings screen's edits) name another
    /// language and asks for views laid out in it, with the settings screen showing `rows`;
    /// asks for views also when they name another colour scheme (ADR-0117); a menu scale
    /// alone asks for none, the views follow it per frame (ADR-0230).
    /// Allocates only on a switch, which follows the player's pick.
    /// Returns whether the language switched.
    pub fn apply(&mut self, settings: &Settings, rows: &Rows, theme: Theme) -> bool {
        let mut switched = false;
        let keys = song_select_keys(settings);
        let restyled = !theme.same_style(&self.theme)
            || settings.gameplay.rules != self.rules
            || self.keys.is_some_and(|known| known != keys);
        self.theme = theme;
        self.rules = settings.gameplay.rules;
        self.keys = Some(keys);
        if settings.general.language != self.applied {
            self.applied.clone_from(&settings.general.language);
            let tag = self.applied.as_deref().unwrap_or(FALLBACK_LANGUAGE);
            if let Err(e) = self.localizer.set_language(tag) {
                // The file reader keeps unknown tags out; nothing to lay out again.
                tracing::warn!("settings: general.language: {e}");
            } else {
                switched = true;
            }
        }
        if (switched || restyled) && self.link.is_some() {
            self.switches += 1;
            // A request the full ring refused is freed here: a player's pick, as a commit
            // of the settings is.
            self.pending = Some(Box::new(Rebuild {
                rows: rows.clone(),
                settings: settings.clone(),
                theme,
                switch: self.switches,
            }));
        }
        if let Some(link) = &mut self.link
            && let Some(rebuild) = self.pending.take()
            && let Err(rebuild) = link.request(rebuild)
        {
            self.pending = Some(rebuild);
        }
        switched
    }
}

/// A URL as the menu's tile shows it: without the scheme and the last slash.
fn shown_address(url: &str) -> String {
    url.trim_start_matches("https://")
        .trim_end_matches('/')
        .to_owned()
}

#[cfg(test)]
mod tests;

/// `key` with each named argument replaced by a placeholder the results screen B fills in
/// (ADR-0248): the first by [`slam_ui::results::pen::ARG1`], the second by `ARG2`.
fn template(localizer: &Localizer, key: &str, names: &[&str]) -> String {
    let mut args = slam_ui::i18n::FluentArgs::new();
    for (name, placeholder) in names.iter().zip(["\u{1}", "\u{2}"]) {
        args.set(*name, placeholder);
    }
    localizer.format(key, Some(&args)).into_owned()
}

/// The texts of the results screen B (ADR-0248).
fn board_labels(localizer: &Localizer) -> slam_ui::results::board_view::BoardLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    let t = |key: &str, names: &[&str]| template(localizer, key, names);
    slam_ui::results::board_view::BoardLabels {
        mapped_by: t("results-b-mapped-by", &["mapper"]),
        played_by: t("results-b-played-by", &["player", "date"]),
        personal_best: t("results-b-personal-best", &["score", "rank"]),
        accuracy: text("results-b-accuracy"),
        max_combo: text("results-b-max-combo"),
        performance: text("results-b-performance"),
        breakdown: text("results-b-breakdown"),
        if_fc: t("results-b-if-fc", &["pp"]),
        aim: text("results-b-aim"),
        speed: text("results-b-speed"),
        accuracy_pp: text("results-b-accuracy-pp"),
        details: text("results-b-details"),
        slider_breaks: text("results-b-slider-breaks"),
        slider_ends: text("results-b-slider-ends"),
        combo_breaks: text("results-b-combo-breaks"),
        keys: text("results-b-keys"),
        aim_error: text("results-b-aim-error"),
        spinner_speed: text("results-b-spinner-speed"),
        judgements: text("results-b-judgements"),
        objects: t("results-b-objects", &["count"]),
        objects_word: text("results-b-objects-word"),
        miss: text("results-b-miss"),
        max_combo_row: text("results-b-max-combo-row"),
        timing: text("results-b-timing"),
        early_axis: t("results-b-early-axis", &["ms"]),
        late_axis: t("results-b-late-axis", &["ms"]),
        great_window: t("results-b-great-window", &["ms"]),
        average: text("results-b-average"),
        early_late: text("results-b-early-late"),
        unstable_rate: text("results-b-unstable-rate"),
        hit_error: text("results-b-hit-error"),
        drift_late: t("results-b-drift-late", &["from", "to"]),
        drift_early: t("results-b-drift-early", &["from", "to"]),
        legend_early: text("results-b-legend-early"),
        legend_late: text("results-b-legend-late"),
        health: text("results-b-health"),
        lowest: t("results-b-lowest", &["percent"]),
        legend_health: text("results-b-legend-health"),
        legend_slider_break: text("results-b-legend-slider-break"),
        misses: text("results-b-misses"),
        browse: text("results-b-browse"),
        local: text("results-b-local"),
        local_place: t("results-b-local-place", &["place", "count"]),
        back: text("results-b-back"),
        retry: text("results-b-retry"),
        replay: text("results-b-replay"),
        export: text("results-b-export"),
        replay_unavailable: text("results-b-replay-unavailable"),
        no_detail: text("results-b-no-detail"),
        loading: text("results-b-loading"),
        ms: text("results-b-ms"),
        radii: text("results-b-radii"),
        rpm: text("results-b-rpm"),
        reasons: reason_names(localizer),
        stat_names: slam_ui::results::StatKind::ALL
            .map(|kind| text(super::results_label_key(kind))),
        argon_mods: text("results-b-argon-mods"),
        argon_best: text("results-b-argon-best"),
        argon_perfect: text("results-b-argon-perfect"),
        argon_achieved: t("results-b-argon-achieved", &["date"]),
    }
}

fn reason_names(localizer: &Localizer) -> [String; slam_ui::results::misses::MissReason::COUNT] {
    [
        "results-reason-no-press",
        "results-reason-too-early",
        "results-reason-too-late",
        "results-reason-off-circle",
        "results-reason-locked",
        "results-reason-slider-break",
        "results-reason-slider-end",
        "results-reason-spinner",
    ]
    .map(|key| localizer.format(key, None).into_owned())
}

/// The texts of the miss browser (ADR-0248).
fn browser_labels(localizer: &Localizer) -> slam_ui::results::misses_view::BrowserLabels {
    let text = |key: &str| localizer.format(key, None).into_owned();
    let t = |key: &str, names: &[&str]| template(localizer, key, names);
    slam_ui::results::misses_view::BrowserLabels {
        title: text("results-misses-title"),
        kept: text("results-misses-kept"),
        filter: text("results-misses-filter"),
        filters: [
            text("results-misses-filter-all"),
            text("results-misses-filter-circles"),
            text("results-misses-filter-sliders"),
            text("results-misses-filter-spinners"),
        ],
        frame_press: t("results-misses-frame-press", &["ms", "numbers"]),
        frame_target: t("results-misses-frame-target", &["ms", "numbers"]),
        press_tag: t("results-misses-press-tag", &["timing"]),
        distance_tag: t("results-misses-distance-tag", &["distance"]),
        facts: [
            text("results-misses-fact-time"),
            text("results-misses-fact-object"),
            text("results-misses-fact-timing"),
            text("results-misses-fact-distance"),
        ],
        object: t("results-misses-object", &["index", "kind"]),
        kinds: [
            text("results-misses-kind-circle"),
            text("results-misses-kind-slider-head"),
            text("results-misses-kind-slider-tick"),
            text("results-misses-kind-slider-end"),
            text("results-misses-kind-spinner"),
        ],
        why: [
            t("results-misses-why-no-press", &[]),
            t("results-misses-why-too-early", &["ms", "window"]),
            t("results-misses-why-too-late", &["ms", "window"]),
            t("results-misses-why-off-circle", &["distance"]),
            t("results-misses-why-locked", &[]),
            t("results-misses-why-slider-break", &["distance"]),
            t("results-misses-why-slider-end", &[]),
            t("results-misses-why-spinner", &[]),
        ],
        watch_from: text("results-misses-watch-from"),
        unavailable: text("results-misses-unavailable"),
        reasons: reason_names(localizer),
        ms: text("results-b-ms"),
        radii: text("results-b-radii"),
        px: text("results-b-px"),
        factor: t("results-misses-factor", &["whole", "fraction"]),
        seconds: t("results-misses-seconds", &["whole", "hundredths"]),
        loading: text("results-misses-preview-loading"),
        cursor_only: text("results-misses-preview-cursor"),
    }
}
