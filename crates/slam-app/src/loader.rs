//! The shell's play loader thread (ADR-0045): prepares plays off the hot paths and frees
//! what the update and draw threads are done with, so neither frees a play's memory.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use crate::results_detail::DetailMessage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use slam_audio::{MusicEvent, PlayError};
use slam_osu::mods::ModSet;
use slam_play::PlaySession;
use slam_render::Limits;
use slam_text::FontRegistry;
use slam_ui::i18n::Localizer;

use crate::hud_layouts::migrate::{resolve, scale_hit_error_meters};
use crate::hud_layouts::{LayoutId, LayoutStore};
use crate::play::scene::{PlayScene, PlaySettings, Prepared, prepare};
use crate::replays::{ReplayBeatmap, ReplayJob};

/// Requests and results in flight: one play is prepared at a time.
const RING: usize = 4;
/// Things to free; when full, the sender frees them itself.
const TRASH: usize = 16;
/// How long the loader sleeps when there is nothing to do.
const POLL: Duration = Duration::from_millis(5);

/// A play to prepare, named by the update thread.
pub struct LoadRequest {
    pub id: u64,
    pub map: PathBuf,
    pub options: PlayOptions,
    /// Rate of the mixer the play's samples are for (ADR-0102).
    pub sample_rate: u32,
}

/// The settings a play takes when it is prepared, sent with each request so that a
/// change applies to the next play (ADR-0048).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayOptions {
    /// How dark the background is, 0 ..= 1.
    pub dim: f64,
    /// Gamma of the play's picture (ADR-0246).
    pub gamma: f64,
    pub beatmap_skins: bool,
    pub beatmap_colours: bool,
    pub beatmap_hitsounds: bool,
    pub always_play_first_combo_break: bool,
    /// The countdown, warning arrows, sounds and break display (ADR-0142).
    pub service: slam_play::service::ServiceOptions,
    /// Sliders snake in as they appear (ADR-0085).
    pub snaking_in: bool,
    /// Sliders snake out behind the ball (ADR-0085).
    pub snaking_out: bool,
    /// Hit lighting on hits.
    pub hit_lighting: bool,
    /// Lazer's `HitAnimations`.
    pub hit_animations: bool,
    /// Combo burst images and sounds at milestones.
    pub combo_bursts: bool,
    /// The key overlay and its animation; `None` is off (ADR-0113).
    pub key_overlay: Option<slam_play::key_overlay::KeyStyle>,
    /// Animates the HUD counters and the health bar.
    pub hud_animations: bool,
    /// The HUD's title and artist in the beatmap's own script (ADR-0315).
    pub original_metadata: bool,
    /// The cursor leaves a trail.
    pub cursor_trail: bool,
    /// Presses leave ripples under the cursor (ADR-0159).
    pub cursor_ripple: bool,
    /// How the skip button looks (ADR-0160).
    pub skip_style: slam_play::skip::SkipStyle,
    /// Size of the cursor (ADR-0086).
    pub cursor_size: f64,
    /// The cursor's size follows the beatmap's circle size.
    pub auto_cursor_size: bool,
    /// Which cursor gameplay draws (ADR-0124); with relative mouse, `system` is `skin`.
    pub cursor_style: slam_ui::cursor::CursorStyle,
    /// The colour scheme of SLAM's cursor; the default one with another style, so that a
    /// change of scheme does not prepare the play again for nothing.
    pub cursor_scheme: slam_ui::theme::ColourScheme,
    /// How far hitsounds pan with the object's position (ADR-0087).
    pub positional_hitsounds_level: f32,
    /// Id of the active HUD layout (ADR-0109); resolved on the loader thread.
    pub hud_layout: String,
    /// The factor of the hit error meters' size ([`crate::settings::HudSettings`]).
    pub meter_scale: f32,
    /// The rules the play's pp goes by.
    pub rules: slam_osu::RulesProfile,
    /// The in-game interface scale of the HUD (ADR-0118).
    pub game_scale: f32,
    /// The chosen skin's folder (ADR-0051); `None` plays on the default skin.
    pub skin: Option<PathBuf>,
    /// The chosen skin profile (ADR-0192), played instead of `skin` when it reads.
    pub skin_profile: Option<crate::skin_profiles::ProfileChoice>,
    /// The mods the player selected; the settings' fixed field is replaced by this.
    pub mods: ModSet,
    /// How many times the skins in use changed on disk (ADR-0200): a new count prepares a
    /// running play again even when nothing else changed.
    pub skin_generation: u64,
}

impl PlayOptions {
    /// The slider snaking choice.
    pub fn snaking(&self) -> slam_play::slider_body::Snaking {
        slam_play::slider_body::Snaking {
            snaking_in: self.snaking_in,
            snaking_out: self.snaking_out,
        }
    }
}

/// A prepared play, or why it could not be.
pub struct LoadResult {
    pub id: u64,
    pub result: Result<Box<Prepared>, String>,
}

/// Something the update thread is done with; messages are logged here.
pub enum Trash {
    Prepared(Box<Prepared>),
    /// Any other value: a finished play's beatmap.
    Other(Box<dyn Send>),
    /// A finished play.
    Session(Box<PlaySession>, Arc<ReplayBeatmap>),
    /// An attempt that passed, or failed and was kept: its replay is saved.
    Replay(ReplayJob),
    /// The path of a saved replay the toast no longer shows (ADR-0154).
    Path(PathBuf),
    /// A failed preparation's message, logged when it failed.
    Message(String),
    /// A track that failed to open.
    Music(MusicEvent),
    /// A track that could not be asked for.
    TrackCommand(PlayError),
    /// A file to write atomically, off the update thread (the playlists, ADR-0232).
    WriteFile {
        path: PathBuf,
        bytes: Vec<u8>,
    },
}

/// Logs and frees `trash`, saving a finished play's replay and score; returns the path of a
/// replay it saved. A passed attempt's results detail goes to `details` (ADR-0248), also
/// for Autoplay, which keeps neither a replay nor a score (ADR-0153).
fn log(
    trash: Trash,
    replays: Option<&Path>,
    scores: Option<&Path>,
    details: Option<&Sender<DetailMessage>>,
) -> Option<PathBuf> {
    match trash {
        Trash::Session(session, _beatmap) => log_hit_errors(&session),
        Trash::Replay(job) => {
            // Practice shows its results and leaves nothing behind (ADR-0265).
            let kept = crate::scores::is_kept_play(job.attempt.mods()) && !job.attempt.practised();
            let passed = crate::scores::is_kept(job.attempt.rank());
            // Only a passed attempt keeps a score or shows the results (ADR-0247, ADR-0248).
            let analysis = passed.then(|| crate::scores::analysis::Analysis::of(&job));
            let mut saved = None;
            let mut recorded = false;
            if kept {
                let replay = match replays {
                    Some(dir) => crate::replays::save(&job, dir),
                    None => {
                        tracing::warn!("replay not saved: no data folder");
                        None
                    }
                };
                saved = replay
                    .as_ref()
                    .zip(replays)
                    .map(|(name, dir)| dir.join(name));
                // The score of a passed attempt follows its replay (ADR-0125).
                if let Some(dir) = scores {
                    recorded = crate::scores::save_passed(&job, replay, dir, analysis.clone());
                }
            }
            if passed && let Some(to) = details {
                // A practiced attempt keeps no replay, but its misses can still be watched.
                let practice = (job.attempt.practised()
                    && crate::scores::is_kept_play(job.attempt.mods()))
                .then(|| crate::replays::save_practice(&job))
                .flatten()
                .map(|path| (path, job.attempt.practice_from()));
                send_detail(
                    &job,
                    analysis.as_ref(),
                    scores,
                    recorded,
                    saved.clone(),
                    practice,
                    to,
                );
            }
            return saved;
        }
        Trash::Music(MusicEvent::Failed { error, .. }) => tracing::warn!("track: {error}"),
        Trash::TrackCommand(error) => tracing::warn!("track: {error}"),
        Trash::WriteFile { path, bytes } => {
            if let Err(e) = crate::atomic_file::write(&path, &bytes) {
                tracing::warn!("{}: not saved: {e}", path.display());
            }
        }
        _ => {}
    }
    None
}

/// Builds the results detail of `job`'s passed attempt and sends it (ADR-0248).
fn send_detail(
    job: &crate::replays::ReplayJob,
    analysis: Option<&crate::scores::analysis::Analysis>,
    scores: Option<&Path>,
    recorded: bool,
    replay: Option<PathBuf>,
    practice: Option<(PathBuf, Option<f64>)>,
    to: &Sender<DetailMessage>,
) {
    use slam_osu::judgement::HitResult;
    let attempt = &job.attempt;
    let records = scores.map_or_else(Vec::new, |dir| {
        crate::scores::load_top(dir, &job.beatmap.hash, usize::MAX, attempt.profile())
    });
    let statistics = attempt.statistics();
    let detail = crate::results_detail::build(&crate::results_detail::Sources {
        analysis,
        map: Some(&job.beatmap.map),
        slider_breaks: statistics.count(HitResult::LargeTickMiss),
        miss_count: statistics.count(HitResult::Miss),
        records: &records,
        current: recorded.then(|| (crate::scores::date_of(job), attempt.score())),
        replay_saved: replay.is_some(),
    });
    let _ = to.send(DetailMessage {
        id: job.play_id,
        detail: Arc::new(detail),
        replay,
        practice,
    });
}

/// The results screen shows the average and the unstable rate; the median is only here
/// (ADR-0074).
fn log_hit_errors(session: &PlaySession) {
    tracing::info!("hit errors: {}", session.hit_error_summary());
}

/// What the loader needs to prepare a play.
#[derive(Clone)]
pub struct LoaderConfig {
    /// Each request's [`PlayOptions`] replace the fields they name.
    pub settings: PlaySettings,
    pub limits: Limits,
    pub registry: Arc<FontRegistry>,
    /// Lays out the HUD's texts, again for each play after a language switch (ADR-0091).
    pub localizer: Arc<Localizer>,
    /// Where replays of finished plays are saved; `None` saves none.
    pub replays: Option<PathBuf>,
    /// Where local scores of passed plays are saved (ADR-0125); `None` saves none.
    pub scores: Option<PathBuf>,
    /// Where user HUD layouts live; `None` knows only the built-in ones.
    pub hud_layouts: Option<LayoutStore>,
    /// Where passed attempts' results details go (ADR-0248); `None` builds none.
    pub details: Option<Sender<DetailMessage>>,
    /// Where the miss browser's previews go (ADR-0249); `None` makes none.
    pub previews: Option<Sender<crate::miss_preview::PreviewMessage>>,
}

/// The update thread's end.
pub struct LoaderLink {
    requests: rtrb::Producer<LoadRequest>,
    results: rtrb::Consumer<LoadResult>,
    trash: rtrb::Producer<Trash>,
    /// The paths of replays the loader saved (ADR-0154).
    saved: rtrb::Consumer<PathBuf>,
    /// The miss browser's preview requests (ADR-0249).
    previews: rtrb::Producer<(crate::miss_preview::PreviewRequest, PlayOptions, u32)>,
    /// The preview wanted now: older ones are dropped or stop where they are.
    wanted_preview: Arc<std::sync::atomic::AtomicU64>,
}

impl LoaderLink {
    /// Takes the next saved replay so each save can have its own notification.
    pub fn saved_replay(&mut self) -> Option<PathBuf> {
        self.saved.pop().ok()
    }

    /// Asks for a play of `map` with samples at `sample_rate`; `false` if too many
    /// requests wait.
    pub fn request(
        &mut self,
        id: u64,
        map: PathBuf,
        options: PlayOptions,
        sample_rate: u32,
    ) -> bool {
        self.requests
            .push(LoadRequest {
                id,
                map,
                options,
                sample_rate,
            })
            .is_ok()
    }

    /// Asks for the preview of a miss (ADR-0249), in the play settings of `options` (the
    /// mods are the play's own); `false` if too many requests wait. The answer comes on the
    /// configured channel.
    pub fn request_preview(
        &mut self,
        request: crate::miss_preview::PreviewRequest,
        options: PlayOptions,
        sample_rate: u32,
    ) -> bool {
        // First: the loader drops what it holds of older ones as soon as it looks.
        self.wanted_preview.store(request.id, Ordering::Relaxed);
        self.previews.push((request, options, sample_rate)).is_ok()
    }

    /// A finished preparation, if any.
    pub fn poll(&mut self) -> Option<LoadResult> {
        self.results.pop().ok()
    }

    /// Asks the loader to write `bytes` to `path` atomically; `false` if it is behind (the
    /// caller asks again later).
    pub fn write_file(&mut self, path: PathBuf, bytes: Vec<u8>) -> bool {
        self.trash.push(Trash::WriteFile { path, bytes }).is_ok()
    }

    /// Hands `trash` to the loader to free; frees it here if the loader is behind.
    pub fn free(&mut self, trash: Trash) {
        if let Err(rtrb::PushError::Full(Trash::Replay(_))) = self.trash.push(trash) {
            tracing::warn!("replay not saved: the loader is behind");
        }
    }
}

/// The draw thread's end: scenes it no longer shows.
pub struct SceneTrash {
    trash: rtrb::Producer<PlayScene>,
    /// The miss previews' snapshots (ADR-0249).
    frames: rtrb::Producer<crate::miss_preview::PreviewFrames>,
}

impl SceneTrash {
    /// Hands `scene` (stopped) to the loader to free; frees it here if the loader is behind.
    pub fn free(&mut self, scene: PlayScene) {
        let _ = self.trash.push(scene);
    }

    /// Hands a miss preview's snapshots to the loader to free; frees them here if the
    /// loader is behind.
    pub fn free_frames(&mut self, frames: crate::miss_preview::PreviewFrames) {
        let _ = self.frames.push(frames);
    }
}

/// The loader thread; stops and joins on drop, freeing what is left.
pub struct LoaderThread {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for LoaderThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Sets the loader's play settings from `options` and `sample_rate`, as a play of them is
/// prepared.
pub(crate) fn apply_options(config: &mut LoaderConfig, options: PlayOptions, sample_rate: u32) {
    config.settings.sample_rate = sample_rate;
    config.settings.dim = options.dim;
    config.settings.gamma = options.gamma;
    config.settings.beatmap_skins = options.beatmap_skins;
    config.settings.beatmap_colours = options.beatmap_colours;
    config.settings.beatmap_hitsounds = options.beatmap_hitsounds;
    config.settings.always_play_first_combo_break = options.always_play_first_combo_break;
    config.settings.service = options.service;
    let store = config
        .hud_layouts
        .as_ref()
        .map(|store| store.with_skin(options.skin.clone()));
    let mut layout = resolve(store.as_ref(), &options.hud_layout);
    scale_hit_error_meters(&mut layout, f64::from(options.meter_scale));
    config.settings.hud_layout = layout.gameplay;
    config.settings.pause_layout = layout.pause;
    config.settings.hud_sprites = config
        .hud_layouts
        .as_ref()
        .and_then(|store| store.sprites_dir(&LayoutId::parse(&options.hud_layout)?));
    config.settings.game_scale = options.game_scale;
    config.settings.scores.clone_from(&config.scores);
    config.settings.scores_profile = options.rules;
    config.settings.snaking = options.snaking();
    config.settings.hit_lighting = options.hit_lighting;
    config.settings.hit_animations = options.hit_animations;
    config.settings.combo_bursts = options.combo_bursts;
    config.settings.key_overlay = options.key_overlay;
    config.settings.hud_animations = options.hud_animations;
    config.settings.original_metadata = options.original_metadata;
    config.settings.cursor_trail = options.cursor_trail;
    config.settings.cursor_ripple = options.cursor_ripple;
    config.settings.skip_style = options.skip_style;
    config.settings.cursor_size = options.cursor_size as f32;
    config.settings.auto_cursor_size = options.auto_cursor_size;
    config.settings.cursor_style = options.cursor_style;
    config.settings.cursor_scheme = options.cursor_scheme;
    config.settings.positional_hitsounds_level = options.positional_hitsounds_level;
    config.settings.skin = options.skin;
    config.settings.skin_profile = options.skin_profile;
    config.settings.mods = options.mods;
}

/// Prepares the scene of a miss preview (ADR-0249) in the settings of `options` with the
/// play's mods and hands it to a thread that plays the replay up to the miss; failures are
/// answered at once.
fn prepare_preview(
    config: &mut LoaderConfig,
    request: crate::miss_preview::PreviewRequest,
    options: PlayOptions,
    sample_rate: u32,
    hud_labels: &slam_play::hud::HudLabels,
    wanted: &Arc<std::sync::atomic::AtomicU64>,
) {
    use crate::miss_preview::{PreviewMessage, mods_of, read_replay, spawn_capture};
    let Some(to) = config.previews.clone() else {
        return;
    };
    let id = request.id;
    let fail = |error: String| {
        tracing::warn!("miss preview {id}: {error}");
        let _ = to.send(PreviewMessage {
            id,
            result: Err(error),
        });
    };
    let replay = match request.replay.as_deref().map(read_replay).transpose() {
        Ok(replay) => replay,
        Err(e) => return fail(e),
    };
    let mods = match mods_of(replay.as_ref(), &request.mods) {
        Ok(mods) => mods,
        Err(e) => return fail(e),
    };
    if !mods.is_supported() {
        return fail("unsupported mods".to_owned());
    }
    // Without a replay only Autoplay (or Cinema) plays by itself.
    if replay.is_none() && !mods.is_autoplay() {
        return fail("no replay".to_owned());
    }
    apply_options(config, options, sample_rate);
    config.settings.mods = mods;
    match prepare(
        &request.map,
        &config.settings,
        config.limits,
        Arc::clone(&config.registry),
        hud_labels,
    ) {
        Ok(prepared) => {
            let Prepared {
                beatmap,
                mods,
                sounds,
                scene,
                ..
            } = prepared;
            spawn_capture(
                id,
                scene,
                beatmap,
                mods,
                request.profile,
                sounds,
                replay,
                request.practice_from,
                request.miss_ms,
                to.clone(),
                Arc::clone(wanted),
            );
        }
        Err(e) => fail(e),
    }
}

/// Starts the loader on a thread named `slam-play-loader`.
pub fn spawn(mut config: LoaderConfig) -> std::io::Result<(LoaderLink, SceneTrash, LoaderThread)> {
    let (requests, mut request_rx) = rtrb::RingBuffer::new(RING);
    let (mut result_tx, results) = rtrb::RingBuffer::new(RING);
    let (trash, mut trash_rx) = rtrb::RingBuffer::<Trash>::new(TRASH);
    let (mut saved_tx, saved) = rtrb::RingBuffer::<PathBuf>::new(RING);
    let (scene_trash, mut scene_rx) = rtrb::RingBuffer::<PlayScene>::new(TRASH);
    let (frames_trash, mut frames_rx) =
        rtrb::RingBuffer::<crate::miss_preview::PreviewFrames>::new(TRASH);
    let (previews, mut preview_rx) =
        rtrb::RingBuffer::<(crate::miss_preview::PreviewRequest, PlayOptions, u32)>::new(RING);
    let wanted_preview = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let wanted = Arc::clone(&wanted_preview);
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("slam-play-loader".to_owned())
        .spawn(move || {
            let mut hud_labels = crate::play::scene::hud_labels(&config.localizer);
            let mut generation = config.localizer.generation();
            while !flag.load(Ordering::Relaxed) {
                let mut idle = true;
                while let Ok(trash) = trash_rx.pop() {
                    if let Some(path) = log(
                        trash,
                        config.replays.as_deref(),
                        config.scores.as_deref(),
                        config.details.as_ref(),
                    ) {
                        // Full: the update thread is gone or far behind; no toast then.
                        let _ = saved_tx.push(path);
                    }
                    idle = false;
                }
                while scene_rx.pop().is_ok() {
                    idle = false;
                }
                while frames_rx.pop().is_ok() {
                    idle = false;
                }
                if result_tx.slots() > 0
                    && let Ok(LoadRequest {
                        id,
                        map,
                        options,
                        sample_rate,
                    }) = request_rx.pop()
                {
                    idle = false;
                    let rules = options.rules;
                    apply_options(&mut config, options, sample_rate);
                    // The generation first: a switch while laying out shows next time.
                    let current = config.localizer.generation();
                    if current != generation {
                        generation = current;
                        hud_labels = crate::play::scene::hud_labels(&config.localizer);
                    }
                    let result = prepare(
                        &map,
                        &config.settings,
                        config.limits,
                        Arc::clone(&config.registry),
                        &hud_labels,
                    )
                    .map(|mut prepared| {
                        if prepared.shows_pp {
                            prepared.live_pp = crate::play::live_pp::spawn(
                                prepared.beatmap_bytes.clone(),
                                prepared.mods.clone(),
                                rules,
                            );
                        }
                        Box::new(prepared)
                    })
                    .inspect_err(|e| tracing::warn!("{e}"));
                    // A slot was free and this thread is the only producer.
                    let _ = result_tx.push(LoadResult { id, result });
                }
                // Only the newest request: the browser moved on from the others.
                let mut newest = None;
                while let Ok(request) = preview_rx.pop() {
                    newest = Some(request);
                }
                if let Some((request, options, sample_rate)) = newest
                    && request.id == wanted.load(Ordering::Relaxed)
                {
                    idle = false;
                    let current = config.localizer.generation();
                    if current != generation {
                        generation = current;
                        hud_labels = crate::play::scene::hud_labels(&config.localizer);
                    }
                    prepare_preview(
                        &mut config,
                        request,
                        options,
                        sample_rate,
                        &hud_labels,
                        &wanted,
                    );
                }
                if idle {
                    std::thread::sleep(POLL);
                }
            }
            // Replays of the last plays are still saved when the game closes.
            while let Ok(trash) = trash_rx.pop() {
                log(
                    trash,
                    config.replays.as_deref(),
                    config.scores.as_deref(),
                    None,
                );
            }
        })?;
    Ok((
        LoaderLink {
            requests,
            results,
            trash,
            saved,
            previews,
            wanted_preview,
        },
        SceneTrash {
            trash: scene_trash,
            frames: frames_trash,
        },
        LoaderThread {
            stop,
            thread: Some(thread),
        },
    ))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Instant;

    use slam_play::slider_body::Snaking;
    use slam_ui::i18n::Localizer;

    use super::*;

    fn options() -> PlayOptions {
        PlayOptions {
            dim: 0.7,
            gamma: 1.0,
            beatmap_skins: true,
            beatmap_colours: true,
            beatmap_hitsounds: true,
            always_play_first_combo_break: true,
            service: slam_play::service::ServiceOptions::default(),
            snaking_in: false,
            snaking_out: false,
            hit_lighting: true,
            hit_animations: true,
            combo_bursts: true,
            key_overlay: None,
            hud_animations: true,
            original_metadata: false,
            cursor_trail: true,
            cursor_ripple: false,
            skip_style: slam_play::skip::SkipStyle::Skin,
            cursor_size: 1.0,
            auto_cursor_size: false,
            cursor_style: slam_ui::cursor::CursorStyle::Skin,
            cursor_scheme: slam_ui::theme::ColourScheme::default(),
            positional_hitsounds_level: 0.2,
            hud_layout: "builtin:stable".into(),
            meter_scale: 1.0,
            rules: slam_osu::RulesProfile::Lazer,
            game_scale: 1.0,
            skin: None,
            skin_profile: None,
            mods: ModSet::default(),
            skin_generation: 0,
        }
    }

    fn config() -> LoaderConfig {
        LoaderConfig {
            settings: PlaySettings::default(),
            limits: Limits {
                max_texture_size: 4096,
                max_uniform_block_size: 16384,
                max_uniform_buffer_slots: 12,
                max_texture_slots: 16,
            },
            registry: Arc::new(FontRegistry::with_builtin()),
            localizer: Arc::new(Localizer::builtin().unwrap()),
            replays: None,
            scores: None,
            hud_layouts: None,
            details: None,
            previews: None,
        }
    }

    fn wait(link: &mut LoaderLink) -> LoadResult {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(result) = link.poll() {
                return result;
            }
            assert!(Instant::now() < deadline, "the loader did not answer");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_skins_own_layout_follows_the_skin() {
        let root = std::env::temp_dir().join(format!("slam-loader-hud-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let skin = |name: &str, x: f32| {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let json = format!(
                r#"{{"Version":1,"DrawableInfo":{{"osu":[],"global":[
                {{"Type":"osu.Game.Screens.Play.HUD.BPMCounter","Position":{{"x":{x},"y":0}}}}]}}}}"#
            );
            std::fs::write(dir.join("MainHUDComponents.json"), json).unwrap();
            dir
        };
        let (a, b) = (skin("a", 16.0), skin("b", 32.0));
        let mut config = config();
        config.hud_layouts = Some(crate::hud_layouts::LayoutStore::new(root.join("layouts")));
        let mut x_with = |skin: Option<PathBuf>| {
            let options = PlayOptions {
                hud_layout: "builtin:skin".into(),
                skin,
                ..options()
            };
            apply_options(&mut config, options, 48_000);
            config.settings.hud_layout[0].position[0]
        };
        assert_eq!(x_with(Some(a)), 10.0);
        assert_eq!(x_with(Some(b)), 20.0);
        // The default skin has no layout of its own: the stable one.
        assert_eq!(x_with(None), 0.0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn plays_are_prepared_and_failures_reported() {
        let (mut link, _scenes, thread) = spawn(config()).unwrap();
        let map =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
        assert!(link.request(7, map, options(), slam_audio::DEFAULT_SAMPLE_RATE));
        let result = wait(&mut link);
        assert_eq!(result.id, 7);
        let prepared = result.result.unwrap();
        assert!(!prepared.beatmap.hit_objects.is_empty());
        assert_eq!(prepared.scene.dim(), 0.7);
        link.free(Trash::Prepared(prepared));

        assert!(link.request(
            8,
            PathBuf::from("/nonexistent/map.osu"),
            options(),
            slam_audio::DEFAULT_SAMPLE_RATE
        ));
        let result = wait(&mut link);
        assert_eq!(result.id, 8);
        assert!(result.result.is_err());
        drop(thread);
    }

    #[test]
    fn a_miss_preview_is_prepared_and_played_up_to_the_miss() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (mut link, _scenes, thread) = spawn(LoaderConfig {
            previews: Some(tx),
            ..config()
        })
        .unwrap();
        let map =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
        let request = |id| crate::miss_preview::PreviewRequest {
            practice_from: None,
            id,
            map: map.clone(),
            replay: None,
            mods: vec!["AT".to_owned()],
            profile: slam_osu::RulesProfile::Lazer,
            miss_ms: 33_696.0,
        };
        assert!(link.request_preview(request(4), options(), slam_audio::DEFAULT_SAMPLE_RATE));
        let message = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(message.id, 4);
        let ready = message.result.unwrap();
        assert!(ready.frames.len() > 100);
        // Without a replay nothing but Autoplay plays.
        let mut plain = request(5);
        plain.mods.clear();
        assert!(link.request_preview(plain, options(), slam_audio::DEFAULT_SAMPLE_RATE));
        let message = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(message.id, 5);
        assert!(message.result.is_err());
        drop(ready);
        drop(thread);
    }

    #[test]
    fn a_skin_that_does_not_load_falls_back_to_the_default() {
        let (mut link, _scenes, thread) = spawn(config()).unwrap();
        let map =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
        let options = PlayOptions {
            skin: Some(PathBuf::from("/nonexistent/Skins/Gone")),
            ..options()
        };
        assert!(link.request(3, map, options, slam_audio::DEFAULT_SAMPLE_RATE));
        let result = wait(&mut link);
        assert_eq!(result.id, 3);
        link.free(Trash::Prepared(result.result.unwrap()));
        drop(thread);
    }

    /// Records the rates of the samples it is asked to play.
    #[derive(Default)]
    struct Rates(Vec<u32>);

    impl slam_play::gameplay_sounds::VoiceSink for Rates {
        fn play_voice(
            &mut self,
            sample: &Arc<slam_audio::Sample>,
            _: slam_audio::VoiceParams,
        ) -> Result<slam_audio::VoiceId, slam_audio::PlayError> {
            self.0.push(sample.sample_rate());
            Ok(slam_audio::VoiceId::NONE)
        }
        fn stop_voice(&mut self, _: slam_audio::VoiceId) -> Result<(), slam_audio::PlayError> {
            Ok(())
        }
        fn set_voice_balance(
            &mut self,
            _: slam_audio::VoiceId,
            _: f32,
        ) -> Result<(), slam_audio::PlayError> {
            Ok(())
        }
        fn set_voice_gain(
            &mut self,
            _: slam_audio::VoiceId,
            _: f32,
            _: f64,
        ) -> Result<(), slam_audio::PlayError> {
            Ok(())
        }
        fn set_voice_rate(
            &mut self,
            _: slam_audio::VoiceId,
            _: f64,
        ) -> Result<(), slam_audio::PlayError> {
            Ok(())
        }
    }

    #[test]
    fn samples_are_prepared_at_the_rate_of_the_request() {
        let (mut link, _scenes, thread) = spawn(config()).unwrap();
        let map =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
        for (id, rate) in [(1, 44_100), (2, 96_000)] {
            assert!(link.request(id, map.clone(), options(), rate));
            let mut prepared = wait(&mut link).result.unwrap();
            let mut sink = Rates::default();
            prepared.sounds.play_fail(&mut sink);
            assert_eq!(sink.0, [rate]);
            link.free(Trash::Prepared(prepared));
        }
        drop(thread);
    }

    #[test]
    fn each_play_takes_the_options_of_its_request() {
        let (mut link, _scenes, thread) = spawn(config()).unwrap();
        let map =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
        for (id, dim) in [(1, 0.25), (2, 0.9)] {
            let options = PlayOptions { dim, ..options() };
            assert!(link.request(id, map.clone(), options, slam_audio::DEFAULT_SAMPLE_RATE));
            let result = wait(&mut link);
            assert_eq!(result.id, id);
            let prepared = result.result.unwrap();
            assert_eq!(prepared.scene.dim(), dim);
            link.free(Trash::Prepared(prepared));
        }
        drop(thread);
    }

    #[test]
    fn a_play_takes_the_view_settings_of_its_request() {
        let (mut link, _scenes, thread) = spawn(config()).unwrap();
        let map =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
        for (id, on) in [(1, true), (2, false)] {
            let options = PlayOptions {
                snaking_in: on,
                snaking_out: !on,
                hit_lighting: on,
                hit_animations: on,
                combo_bursts: on,
                key_overlay: on.then_some(slam_play::key_overlay::KeyAnimation::Lazer.into()),
                cursor_trail: on,
                ..options()
            };
            assert!(link.request(id, map.clone(), options, slam_audio::DEFAULT_SAMPLE_RATE));
            let prepared = wait(&mut link).result.unwrap();
            let view = prepared.scene.view();
            assert_eq!(
                view.sliders.snaking,
                Snaking {
                    snaking_in: on,
                    snaking_out: !on
                }
            );
            assert_eq!(view.judgements.style.hit_lighting, on);
            assert_eq!(view.circles.style.hit_animations, on);
            assert_eq!(view.cursor.trail_shown(), on);
            assert_eq!(view.resume.trail_shown(), on);
            link.free(Trash::Prepared(prepared));
        }
        drop(thread);
    }

    #[test]
    fn a_play_sizes_its_cursor_by_the_circle_size_with_mods() {
        use slam_osu::mods::Mod;
        use slam_play::cursor::CursorScale;
        let (mut link, _scenes, thread) = spawn(config()).unwrap();
        // No `CircleSize`: 5, and 6.5 with HR.
        let map =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
        let hr = ModSet::new(vec![Mod::from_acronym("HR")]).unwrap();
        for (id, auto, mods, scale) in [
            (1, false, hr.clone(), 1.5),
            // 1.5 × 1.8 × (1 − 0.7 × (6.5 − 5) / 5) / 2.
            (2, true, hr, 1.0665),
            (3, true, ModSet::default(), 1.5 * 0.9),
        ] {
            let options = PlayOptions {
                cursor_size: 1.5,
                auto_cursor_size: auto,
                mods,
                ..options()
            };
            assert!(link.request(id, map.clone(), options, slam_audio::DEFAULT_SAMPLE_RATE));
            let prepared = wait(&mut link).result.unwrap();
            let view = prepared.scene.view();
            let CursorScale { size, scale: got } = view.cursor.scale();
            assert_eq!(size, 1.5);
            assert!((got - scale).abs() < 1e-5, "{id}: {got}");
            link.free(Trash::Prepared(prepared));
        }
        drop(thread);
    }

    #[test]
    fn a_play_takes_the_mods_of_its_request_and_the_next_does_not_keep_them() {
        use slam_osu::mods::Mod;
        let (mut link, _scenes, thread) = spawn(config()).unwrap();
        let map =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
        let dt = ModSet::new(vec![Mod::from_acronym("DT")]).unwrap();
        for (id, mods) in [(1, dt), (2, ModSet::default())] {
            let options = PlayOptions {
                mods: mods.clone(),
                ..options()
            };
            assert!(link.request(id, map.clone(), options, slam_audio::DEFAULT_SAMPLE_RATE));
            let prepared = wait(&mut link).result.unwrap();
            assert_eq!(prepared.mods, mods);
            link.free(Trash::Prepared(prepared));
        }
        drop(thread);
    }

    #[test]
    fn every_saved_replay_is_taken_in_order() {
        let (requests, _request_rx) = rtrb::RingBuffer::new(RING);
        let (_result_tx, results) = rtrb::RingBuffer::new(RING);
        let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(TRASH);
        let (mut saved_tx, saved) = rtrb::RingBuffer::<PathBuf>::new(RING);
        let (previews, _preview_rx) = rtrb::RingBuffer::new(RING);
        let mut link = LoaderLink {
            requests,
            results,
            trash,
            saved,
            previews,
            wanted_preview: Arc::default(),
        };
        assert_eq!(link.saved_replay(), None);
        for name in ["a.osr", "b.osr", "c.osr"] {
            saved_tx.push(PathBuf::from(name)).unwrap();
        }
        for name in ["a.osr", "b.osr", "c.osr"] {
            assert_eq!(link.saved_replay(), Some(PathBuf::from(name)));
        }
        assert_eq!(link.saved_replay(), None);
    }

    /// Practice shows its results and leaves nothing on the disk; a normal attempt on the
    /// same beatmap leaves its replay and its score.
    #[test]
    fn practice_saves_neither_a_replay_nor_a_score() {
        use slam_play::hitsounds::{Hitsounds, SampleCache, SampleSkins};
        use slam_play::{GameplaySounds, PlayfieldLayout, SoundSettings};
        let bytes = include_bytes!("../tests/data/screenshots/maps/scene/scene.osu");
        let map = slam_osu::Beatmap::decode(bytes).unwrap();
        let mods = slam_osu::ModSet::default();
        let root = std::env::temp_dir().join(format!("slam-practice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (replays, scores) = (root.join("replays"), root.join("scores"));
        let files = |dir: &Path| std::fs::read_dir(dir).map_or(0, |entries| entries.count());
        let skin = root.join("skin");
        std::fs::create_dir_all(&skin).unwrap();
        let chain = slam_skin::SkinChain::new(None, slam_skin::Skin::load(&skin).unwrap());
        for (practice, expected) in [(true, 0), (false, 1)] {
            let hitsounds = Hitsounds::new(
                &map,
                SampleSkins {
                    beatmap: None,
                    chain: &chain,
                },
                &mut SampleCache::new(48_000, 2),
            );
            let sounds = GameplaySounds::new(&map, hitsounds, SoundSettings::for_mods(&mods));
            let layout = PlayfieldLayout::new(640.0, 480.0);
            let mut play = crate::offline::OfflinePlay::new(&map, &mods, sounds, layout);
            if practice {
                play.practise_from(0.0);
            }
            let end = play.target_ns(12_000.0);
            play.run_to(end, |_| {});
            let attempt = play.take_finished_attempt().expect("played to the end");
            assert_eq!(attempt.practised(), practice);
            let job = ReplayJob {
                attempt,
                beatmap: Arc::new(ReplayBeatmap {
                    hash: "0123456789abcdef0123456789abcdef".to_owned(),
                    map: map.clone(),
                    bytes: bytes.to_vec(),
                    name: "scene".to_owned(),
                }),
                ended: std::time::SystemTime::now(),
                play_id: 7,
            };
            let (to, details) = std::sync::mpsc::channel();
            let saved = log(Trash::Replay(job), Some(&replays), Some(&scores), Some(&to));
            assert_eq!(saved.is_none(), practice);
            assert_eq!((files(&replays), files(&scores)), (expected, expected));
            let detail = details.try_recv().expect("the results show either way");
            assert_eq!(detail.replay.is_none(), practice);
            // Practice keeps its replay for the miss browser's preview only, with where it
            // started.
            assert_eq!(detail.practice.is_some(), practice);
            if let Some((path, from)) = &detail.practice {
                assert!(path.is_file());
                assert!(from.is_some());
                let _ = std::fs::remove_file(path);
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
