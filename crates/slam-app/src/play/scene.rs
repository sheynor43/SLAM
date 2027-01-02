//! A play's preparation and draw side, shared by the `play` command and the shell
//! (ADR-0045): [`prepare`] runs off the hot paths and gives everything a play needs but the
//! track; [`PlayScene`] owns the play's textures, glyphs and GPU resources while it is shown.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_osu::{Beatmap, GameplayMod, ModSet, Vec2};
use slam_play::circles::{
    CircleMods, CircleSettings, CircleSkinConfig, CircleStyle, CircleVisuals, HitCircles,
};
use slam_play::cursor::{CursorScale, CursorView, MAX_CURSOR_SPRITES};
use slam_play::fail::FailFrame;
use slam_play::gameplay_sounds::DEFAULT_POSITIONAL_LEVEL;
use slam_play::hud::OFFSET_PLACEHOLDER;
use slam_play::hud_info::{ATTRIBUTES, BeatmapTexts};
use slam_play::judgements::JudgementView;
use slam_play::resume::MAX_TARGET_SPRITES;
use slam_play::slider_body::Snaking;
use slam_play::sliders::{
    ArrowStyle, BallStyle, HitSliders, MAX_LIVE_SLIDERS, SliderBodies, SliderVisuals,
};
use slam_play::spinners::{HitSpinners, SpinnerStyle, SpinnerVisuals};
use slam_play::{
    BackgroundSettings, BackgroundView, FpsLabels, FpsView, GameplaySounds, Hitsounds, HudLabels,
    HudSetup, HudView, MenuLabels, MenuView, PlaySnapshot, PlayTextures, PlayView, PlayfieldLayout,
    SampleCache, SampleSkins, SoundSettings,
};
use slam_render::shape::{SHAPE_LAYOUT, ShapeBatch};
use slam_render::slider::{SliderBuffer, SliderDraw, SliderMesh, SliderRenderer};
use slam_render::sprite::{
    Affine, DEFAULT_SLOTS, Projection, Sprite, SpriteBatch, SpriteRenderer, SpriteStats, tint_srgb,
};
use slam_render::textures::{TextureId, Textures};
use slam_render::upload::{
    TextureHandle, TextureKind, TextureLoaderConfig, TextureRequests, TextureUploads,
    texture_loader,
};
use slam_render::{
    Blend, Color, Device, DeviceError, Extent, Limits, RenderTargetDesc, TextureFormat, shaders,
};
use slam_skin::{Skin, SkinChain};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::cursor::{CursorStyle, MAX_CURSOR_SHAPES};
use slam_ui::hud_layout::{Builtin, ComponentKind, LayoutElement};
use slam_ui::i18n::{FluentArgs, Localizer};
use slam_ui::theme::Theme;

use super::find_beatmap_file;
use super::fps::{FpsOverlay, MAX_FPS_GLYPHS};

/// The mixer's channels; the shell's output and the `play` command's use them. The rate
/// is the device's (ADR-0102), [`PlaySettings::sample_rate`].
pub(crate) const CHANNELS: u16 = 2;
/// Sprites of one frame: every live circle's pieces, numbers and approach circle (a ring
/// of `RING_QUADS` quads), slider ticks (up to `MAX_LIVE_NESTED`) and repeats, and judgement
/// popups: up to `MAX_POPUPS`, of 150 particles and three sprites each. The worst case is
/// about 28k with the rings, and the HUD's own maximum about 9k; past the capacity the batch would allocate in the frame.
const MAX_SPRITES: usize = 49152;
const _: () = assert!(slam_play::hud::MAX_HUD_SHAPES < MAX_SPRITES / 4);
/// Room in the texture loader's queue for every texture of a play at once: a skin with
/// nearly every element requests about 260, and a full queue fails the preparation if the
/// loader thread has not drained some yet.
const TEXTURE_REQUEST_CAPACITY: usize = 1024;
/// Textures of a play: atlas pages of the skin and the glyphs, and images of their own: too
/// large for a page, or finding the atlas full (ADR-0291). The play's loaders hold at most
/// `TEXTURE_REQUEST_CAPACITY` images, so even a skin that misses the atlas whole fits and
/// the draw thread never grows the set.
const MAX_TEXTURES: usize =
    64 + slam_play::sliders::MAX_ANIMATION_FRAMES + TEXTURE_REQUEST_CAPACITY;
/// Glyph sprites of one frame: the HUD's numbers and the skip button.
const MAX_GLYPH_SPRITES: usize = 256;
/// Gameplay menu and the FPS counter's backing.
const MAX_MENU_SPRITES: usize =
    slam_play::menu_overlay::MAX_MENU_SHAPES + slam_play::fps_view::MAX_FPS_SHAPES;

/// What a play takes from the player's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaySettings {
    /// User skin folder; without it, the default skin.
    pub skin: Option<PathBuf>,
    /// The chosen skin profile (ADR-0192), played instead of `skin` when it reads.
    pub skin_profile: Option<crate::skin_profiles::ProfileChoice>,
    /// Use the beatmap's own skin textures and configuration (lazer's `BeatmapSkins`).
    pub beatmap_skins: bool,
    /// Take colours from the beatmap's skin (lazer's `BeatmapColours`).
    pub beatmap_colours: bool,
    /// Play the beatmap's own hitsound samples (lazer's `BeatmapHitsounds`).
    pub beatmap_hitsounds: bool,
    /// Play the combo break sound on the first break of a play even when the break happens while
    /// the combo is already low (lazer's `OsuSetting.AlwaysPlayFirstComboBreak`, on by default).
    pub always_play_first_combo_break: bool,
    /// The countdown, warning arrows, their sounds and the break display (ADR-0142).
    pub service: slam_play::service::ServiceOptions,
    pub mods: ModSet,
    /// How dark the background is, 0 ..= 1 (lazer's `DimLevel`).
    pub dim: f64,
    /// Gamma of the play's picture (ADR-0246): everything but the pause and fail menus and
    /// the frame counter is drawn with it.
    pub gamma: f64,
    /// The gameplay elements of the active HUD layout (ADR-0109).
    pub hud_layout: Vec<LayoutElement>,
    /// The pause and fail menus' section of the active HUD layout (ADR-0199).
    pub pause_layout: Vec<LayoutElement>,
    /// Where the local scores are, for the table of them; `None` shows the play's own alone.
    pub scores: Option<PathBuf>,
    /// The profile whose scores they are.
    pub scores_profile: slam_osu::RulesProfile,
    /// The active layout's `sprites/` folder; `None` for built-in layouts (ADR-0196).
    pub hud_sprites: Option<PathBuf>,
    /// The in-game interface scale the HUD's elements take (ADR-0118).
    pub game_scale: f32,
    /// Snaking of slider bodies (ADR-0085), off by default unlike lazer.
    pub snaking: Snaking,
    /// Lazer's `HitLighting`.
    pub hit_lighting: bool,
    /// Lazer's `HitAnimations`.
    pub hit_animations: bool,
    /// Combo burst images and sounds at milestones.
    pub combo_bursts: bool,
    /// Lazer's `ShowCursorTrail`.
    pub cursor_trail: bool,
    /// Whether presses leave ripples (ADR-0159).
    pub cursor_ripple: bool,
    /// How the skip button looks, before the skin is known (ADR-0160).
    pub skip_style: slam_play::skip::SkipStyle,
    /// Lazer's `GameplayCursorSize` (ADR-0086).
    pub cursor_size: f32,
    /// Lazer's `AutoCursorSize`: the cursor's size follows the beatmap's circle size.
    pub auto_cursor_size: bool,
    /// Which cursor gameplay draws (ADR-0124): the skin's, SLAM's, or none (the OS cursor
    /// stays).
    pub cursor_style: slam_ui::cursor::CursorStyle,
    /// The colour scheme SLAM's cursor takes its outline from.
    pub cursor_scheme: slam_ui::theme::ColourScheme,
    /// Lazer's `PositionalHitsoundsLevel` (ADR-0087).
    pub positional_hitsounds_level: f32,
    /// Rate of the mixer the samples are prepared for (ADR-0102).
    pub sample_rate: u32,
    /// The key overlay's animation; `None`: no key overlay (ADR-0113).
    pub key_overlay: Option<slam_play::key_overlay::KeyStyle>,
    /// Rolling counters, the combo's pops and the health bar's easing (on by default).
    pub hud_animations: bool,
    /// The HUD shows the title and artist in the beatmap's own script where it has them
    /// (ADR-0315), as lazer's `RomanisableString`.
    pub original_metadata: bool,
}

impl Default for PlaySettings {
    fn default() -> Self {
        Self {
            skin: None,
            skin_profile: None,
            beatmap_skins: true,
            beatmap_colours: true,
            beatmap_hitsounds: true,
            always_play_first_combo_break: true,
            service: slam_play::service::ServiceOptions::default(),
            mods: ModSet::default(),
            dim: BackgroundSettings::default().dim_level,
            gamma: 1.0,
            hud_layout: Builtin::Stable.layout().gameplay,
            scores: None,
            scores_profile: slam_osu::RulesProfile::default(),
            pause_layout: Builtin::Stable.layout().pause,
            hud_sprites: None,
            game_scale: 1.0,
            snaking: Snaking::default(),
            hit_lighting: true,
            hit_animations: true,
            combo_bursts: true,
            cursor_trail: true,
            cursor_ripple: false,
            skip_style: slam_play::skip::SkipStyle::Skin,
            cursor_size: 1.0,
            auto_cursor_size: false,
            cursor_style: slam_ui::cursor::CursorStyle::Skin,
            cursor_scheme: slam_ui::theme::ColourScheme::default(),
            positional_hitsounds_level: DEFAULT_POSITIONAL_LEVEL,
            sample_rate: slam_audio::DEFAULT_SAMPLE_RATE,
            key_overlay: None,
            hud_animations: true,
            original_metadata: false,
        }
    }
}

/// The beatmap and skins of a play, read from disk.
pub(crate) struct Loaded {
    pub beatmap: Beatmap,
    pub audio: PathBuf,
    pub beatmap_skin: Skin,
    pub skins: SkinChain,
    /// The mods that built `beatmap`: the same instance goes on to the play, as lazer's
    /// `Player` hands its one clone to the beatmap and the rulesets' processors.
    pub mods: ModSet,
    /// The background image's name and bytes; `None` when the beatmap names none or it
    /// cannot be read.
    pub background: Option<(String, Vec<u8>)>,
    /// MD5 of the beatmap file, lowercase hex: its replays name it.
    pub beatmap_hash: String,
    /// Original map bytes, kept with the play for post-attempt performance calculation.
    pub beatmap_bytes: Vec<u8>,
    pub song_details: String,
    /// The values of the HUD's beatmap texts (ADR-0252).
    pub attributes: [String; ATTRIBUTES],
}

/// The values of lazer's `BeatmapAttribute` for the beatmap `file` of `bytes` played with
/// `mods`. The star rating and the most pp take a calculation: only with `rating`.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Skinning/Components/BeatmapAttributeText.cs (getValueString)
fn beatmap_attributes(
    metadata: &slam_formats::osu::Metadata,
    beatmap: &Beatmap,
    mods: &ModSet,
    bytes: &[u8],
    rating: bool,
    original: bool,
) -> [String; ATTRIBUTES] {
    // lazer's `RomanisableString`: the original where preferred and not blank (ADR-0315).
    let shown = |romanised: &String, unicode: &String| {
        if original && !unicode.trim().is_empty() {
            unicode.clone()
        } else {
            romanised.clone()
        }
    };
    use slam_osu::statistics as stats;
    let rate = mods.rate().rate;
    let difficulty = stats::adjusted_display_difficulty(beatmap.difficulty_without_mods, mods);
    // `0.##`.
    let short = |v: f32| {
        // .NET rounds a float's 7 significant digits, halves away from zero.
        let digits: f64 = format!("{v:.6e}").parse().unwrap_or_default();
        let text = format!(
            "{:.2}",
            slam_play::hud_info::round_shown(digits * 100.0) / 100.0
        );
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    // `Math.Round(ms).ToFormattedDuration()`.
    let ms = (stats::playable_length(&beatmap.hit_objects) / rate).round_ties_even();
    let seconds = (ms / 1000.0) as u64;
    let length = match seconds / 3600 {
        0 => format!("{:02}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours:02}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    };
    let bpm = 60_000.0 / stats::most_common_beat_length(beatmap);
    let rating = rating.then(|| {
        slam_osu::stars::rating_from_bytes(bytes, &slam_osu::stars::RatingMods::of(mods))
            .inspect_err(|e| tracing::warn!("hud: star rating: {e}"))
            .ok()
    });
    let (stars, pp) = rating.flatten().map_or((0.0, 0.0), |r| (r.stars, r.pp));
    [
        short(difficulty.circle_size),
        short(difficulty.drain_rate),
        short(difficulty.overall_difficulty),
        short(difficulty.approach_rate),
        // Never rounded up to the next whole star.
        format!("{:.2}", (f64::from(stars) * 100.0).floor() / 100.0),
        shown(&metadata.title, &metadata.title_unicode),
        shown(&metadata.artist, &metadata.artist_unicode),
        metadata.version.clone(),
        metadata.creator.clone(),
        length,
        // Not known here.
        String::new(),
        stats::round_bpm(bpm, rate).to_string(),
        metadata.source.clone(),
        format!("{:.0}", pp.round()),
    ]
}

pub(crate) fn load(map: &Path, settings: &PlaySettings, rating: bool) -> Result<Loaded, String> {
    let bytes = std::fs::read(map).map_err(|e| format!("{}: {e}", map.display()))?;
    let file = slam_formats::osu::decode(&bytes)
        .map_err(|e| format!("{}: {e}", map.display()))?
        .beatmap;
    let dir = map.parent().unwrap_or(Path::new("."));
    let audio = dir.join(&file.general.audio_filename);
    let background = file.events.background.as_deref().and_then(|name| {
        let bytes = find_beatmap_file(dir, name).and_then(|path| std::fs::read(path).ok());
        if bytes.is_none() {
            tracing::warn!("background {name}: not found or unreadable");
        }
        bytes.map(|bytes| (name.to_owned(), bytes))
    });
    // The play's start time and the visuals take the preempt of the beatmap with mods applied.
    let mut song_details = format!("{} · {}", file.metadata.title, file.metadata.version);
    let mut mods = settings.mods.clone();
    if !mods.mods().is_empty() {
        song_details.push_str(" · ");
        for (index, m) in mods.ordered().enumerate() {
            if index != 0 {
                song_details.push(' ');
            }
            song_details.push_str(m.acronym());
        }
    }
    let metadata = file.metadata.clone();
    let beatmap = mods
        .playable_beatmap(file)
        .map_err(|e| format!("{}: {e}", map.display()))?;
    let attributes = beatmap_attributes(
        &metadata,
        &beatmap,
        &mods,
        &bytes,
        rating || slam_play::hud_info::needs_rating(&settings.hud_layout),
        settings.original_metadata,
    );
    let beatmap_skin = Skin::load_beatmap(dir, &bytes).map_err(|e| format!("beatmap skin: {e}"))?;
    let default_dir = crate::default_skin::dir()?;
    let default = Skin::load_default(&default_dir)
        .map_err(|e| format!("default skin {}: {e}", default_dir.display()))?;
    // A skin or profile that does not load is not worth cancelling the play: play on the
    // skin, or on the default one.
    let skins = crate::skin_profiles::user_chain(
        settings.skin_profile.as_ref(),
        settings.skin.as_deref(),
        default,
    );
    // `BeatmapSkins` puts the beatmap's textures and configuration in front of the skins (with a
    // profile: after it, unless asked otherwise); its combo colours and samples keep their own
    // settings and read `beatmap_skin`.
    let skins = skins.with_beatmap(settings.beatmap_skins.then(|| beatmap_skin.clone()));
    Ok(Loaded {
        beatmap,
        mods,
        audio,
        beatmap_skin,
        skins,
        background,
        beatmap_hash: crate::replays::md5_hex(&bytes),
        beatmap_bytes: bytes,
        song_details,
        attributes,
    })
}

/// Everything a play needs but its track: the update side's parts and the [`PlayScene`].
pub struct Prepared {
    pub beatmap: Beatmap,
    pub mods: ModSet,
    /// The track to load before the play starts.
    pub audio: PathBuf,
    pub sounds: GameplaySounds,
    pub scene: PlayScene,
    /// The background image's name, for the console.
    pub background_name: Option<String>,
    /// MD5 of the beatmap file, lowercase hex.
    pub beatmap_hash: String,
    pub beatmap_bytes: Vec<u8>,
    /// Whether the HUD shows the pp of the play.
    pub shows_pp: bool,
    /// Its calculator ([`super::live_pp`]), which the loader starts.
    pub live_pp: Option<Box<dyn slam_play::LivePp>>,
}

/// The HUD's texts in the language of `localizer`.
pub fn hud_labels(localizer: &Localizer) -> HudLabels {
    let text = |key: &str| {
        let mut args = FluentArgs::new();
        args.set("offset", OFFSET_PLACEHOLDER);
        args.set("value", OFFSET_PLACEHOLDER);
        localizer.format(key, Some(&args)).into_owned()
    };
    // A line of key hints: each key as written on it and what it does.
    let keys = |line: &[(&str, &str)]| {
        line.iter()
            .map(|&(key, label)| (key.to_owned(), text(label)))
            .collect()
    };
    HudLabels {
        guest: text("player-guest"),
        info: slam_play::hud_info::InfoLabels {
            judgements: [
                "results-great-label",
                "results-ok-label",
                "results-meh-label",
                "results-miss-label",
            ]
            .map(|key| text(key).to_uppercase()),
            score: text("results-score-title").to_uppercase(),
            accuracy: text("results-accuracy-title").to_uppercase(),
            combo: text("song-select-score-combo").to_uppercase(),
            clicks: ["hud-clicks", "hud-per-second"].map(text),
            longest_combo: ["hud-longest", "hud-combo"].map(text),
            black_box: text("hud-black-box"),
        },
        practice: slam_play::practice_view::PracticeLabels {
            title: text("play-practice-title"),
            note: text("play-practice-note"),
            hint: text("play-practice-hint"),
            back: text("play-practice-back"),
            repeat: text("play-practice-repeat"),
            speed: text("play-practice-speed"),
            reset: text("play-practice-reset"),
            end: text("play-practice-end"),
            metronome: slam_play::metronome_view::MetronomeLabels {
                title: text("play-metronome"),
                tempo: text("play-metronome-tempo"),
                bpm: text("play-metronome-bpm"),
                volume: text("play-metronome-volume"),
                division: text("play-metronome-division"),
                sound: text("play-metronome-sound"),
                sounds: slam_play::metronome::MetronomeSound::ALL
                    .map(|sound| text(&format!("play-metronome-sound-{}", sound.name()))),
                accent: text("play-metronome-accent"),
                accent_hint: text("play-metronome-accent-hint"),
            },
        },
        skip: text("play-skip-button"),
        skip_hint: text("key-space"),
        offset_zero: text("play-offset"),
        offset_earlier: text("play-offset-earlier"),
        offset_later: text("play-offset-later"),
        attributes: [
            text("hud-attribute-circle-size"),
            text("hud-attribute-hp-drain"),
            text("hud-attribute-accuracy"),
            text("hud-attribute-approach-rate"),
            text("hud-attribute-star-rating"),
            text("hud-attribute-title"),
            text("hud-attribute-artist"),
            text("hud-attribute-difficulty"),
            text("hud-attribute-creator"),
            text("hud-attribute-length"),
            text("hud-attribute-status"),
            text("hud-attribute-bpm"),
            text("hud-attribute-source"),
            text("hud-attribute-max-pp"),
        ],
        menu: MenuLabels {
            paused: text("play-menu-paused"),
            failed: text("play-menu-failed"),
            continue_button: text("play-menu-continue"),
            retry_button: text("play-menu-retry"),
            quit_button: text("play-menu-quit"),
            save_replay: text("play-menu-save-replay"),
            replay_saved: text("play-menu-replay-saved"),
            replay_unavailable: text("play-menu-replay-unavailable"),
            retry_count: text("play-menu-retry-count"),
            accuracy: text("play-menu-accuracy"),
            practice_button: text("play-menu-practice"),
            practice_hint: text("play-menu-practice-hint"),
            combo: text("play-menu-combo"),
            max_combo: text("play-menu-max-combo"),
            misses: text("play-menu-misses"),
            fail_progress: text("play-menu-fail-progress"),
            pause_keys: keys(&[
                ("Esc", "key-hint-continue"),
                ("\u{2191}\u{2193}", "key-hint-choose"),
                ("Enter", "key-hint-confirm"),
                ("`", "key-hint-hold-retry"),
            ]),
            fail_keys: keys(&[
                ("Esc", "key-hint-quit"),
                ("\u{2191}\u{2193}", "key-hint-choose"),
                ("Enter", "key-hint-confirm"),
                ("F1", "key-hint-save"),
                ("`", "key-hint-hold-retry"),
            ]),
        },
        fps: FpsLabels {
            frame_time: text("fps-counter-frame-time"),
            fps: text("fps-counter-fps"),
            hz: text("fps-counter-hz"),
            events: text("fps-counter-events"),
            buffer: text("fps-counter-buffer"),
            xruns: text("fps-counter-xruns"),
            threads: [
                text("fps-counter-thread-draw"),
                text("fps-counter-thread-update"),
                text("fps-counter-thread-audio"),
                text("fps-counter-thread-input"),
            ],
        },
    }
}

/// The own sprite folders of `layout`'s elements in `sprites` (ADR-0196), loaded as skins
/// with `check`: the folder of the first element of each kind that draws skin textures and
/// names one. A folder that cannot be read is left out with a warning, and elements of its
/// kind draw from the skin.
fn hud_layers(
    layout: &[LayoutElement],
    sprites: Option<&Path>,
    check: slam_skin::ImageCheck,
) -> slam_play::session::HudLayers {
    let mut layers = slam_play::session::HudLayers::default();
    let mut tried: Vec<&ComponentKind> = Vec::new();
    for element in layout {
        layers.circle_digits |= slam_play::hud::takes_circle_digits(element);
        if slam_play::hud::is_sprite(&element.component) {
            let name = element.properties.get(slam_play::hud::SPRITE_NAME);
            let name = name.and_then(|v| v.as_str()).unwrap_or_default();
            let own = element
                .sprite
                .as_ref()
                .zip(sprites)
                .and_then(|(folder, root)| {
                    let dir = root.join(folder);
                    slam_skin::Skin::load(&dir)
                        .inspect_err(|e| tracing::warn!("hud: image folder {}: {e}", dir.display()))
                        .ok()
                });
            let own = own.map(|skin| skin.with_image_check(check.clone()));
            layers.add_sprite(name.to_owned(), own);
            continue;
        }
        let Some(name) = &element.sprite else {
            continue;
        };
        if !slam_play::session::HudLayers::takes(&element.component)
            || tried.contains(&&element.component)
        {
            continue;
        }
        tried.push(&element.component);
        let Some(sprites) = sprites else {
            tracing::warn!(
                "hud: a built-in layout has the sprite folder `{name}`, drawing from the skin"
            );
            continue;
        };
        let dir = sprites.join(name);
        match slam_skin::Skin::load(&dir) {
            Ok(skin) => {
                layers.set(&element.component, skin.with_image_check(check.clone()));
            }
            Err(e) => tracing::warn!(
                "hud: sprite folder {} of `{}`: {e}, drawing from the skin",
                dir.display(),
                element.component.as_str()
            ),
        }
    }
    layers
}

/// The saved scores of the beatmap `hash` for the table of them. Read even if the layout has
/// none: the editor's maker may be given one later.
fn board_scores(
    settings: &PlaySettings,
    hash: &str,
    guest: &str,
) -> Vec<slam_play::hud_info::BoardScore> {
    let Some(dir) = &settings.scores else {
        return Vec::new();
    };
    // One more tells the table that there are others.
    let count = slam_play::hud_info::MAX_BOARD_SCORES + 1;
    crate::scores::load_top(dir, hash, count, settings.scores_profile)
        .into_iter()
        .map(|r| slam_play::hud_info::BoardScore {
            player: if r.player == crate::replays::PLAYER_NAME {
                guest.to_owned()
            } else {
                r.player
            },
            score: r.total_score,
            accuracy: r.accuracy,
            max_combo: r.max_combo,
        })
        .collect()
}

/// `mods` as the HUD shows them.
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Graphics/OsuColour.cs (ForModType)
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/Mods/ModRateAdjust.cs (ExtendedIconInformation)
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModDifficultyAdjust.cs (ExtendedIconInformation)
fn hud_mods(mods: &ModSet) -> Vec<slam_play::hud_info::HudMod> {
    use slam_osu::mods::{GameplayMod, Mod, ModType};
    mods.ordered()
        .map(|m| {
            let [r, g, b] = match m.mod_type() {
                ModType::DifficultyReduction => [0xb2, 0xff, 0x66],
                ModType::DifficultyIncrease => [0xff, 0x66, 0x66],
                ModType::Conversion => [0x8c, 0x66, 0xff],
                ModType::Automation => [0x66, 0xcc, 0xff],
                ModType::Fun => [0xff, 0x66, 0xab],
                ModType::System => [0xff, 0xcc, 0x22],
            }
            .map(|c: u8| f32::from(c) / 255.0);
            let extended = match m {
                Mod::DifficultyAdjust(d) => {
                    let mut set = [
                        ("CS", d.circle_size),
                        ("AR", d.approach_rate),
                        ("OD", d.overall_difficulty),
                        ("HP", d.drain_rate),
                    ]
                    .into_iter()
                    .filter_map(|(name, value)| Some((name, value?)));
                    match (set.next(), set.next()) {
                        (Some((name, value)), None) => format!("{name}{value}"),
                        _ => String::new(),
                    }
                }
                _ => match (m.rate(), Mod::from_acronym(m.acronym()).rate()) {
                    (Some(rate), default) if default.map(|d| d.rate) != Some(rate.rate) => {
                        format!("{:.2}x", rate.rate)
                    }
                    _ => String::new(),
                },
            };
            slam_play::hud_info::HudMod {
                acronym: m.acronym().to_owned(),
                colour: Color::rgb(r, g, b),
                extended,
            }
        })
        .collect()
}

/// The HUD of one layout for a play's scene: [`PlayScene::swap_hud`] puts it in place of
/// another, so a preview changes layouts without a new scene (ADR-0252).
pub struct HudPart {
    hud: HudView,
    /// The layout's skip button as drawn, for clicks on the update side (ADR-0141).
    skip_element: Option<LayoutElement>,
    /// The layout's own sprites with their loader; `None` draws the scene's skin.
    sprites: Option<OwnSprites>,
}

struct OwnSprites {
    requests: TextureRequests,
    uploads: TextureUploads,
    sprites: slam_play::session::HudSprites,
}

impl HudPart {
    /// Destroys the textures its own sprites took in `gpu`, the resources of the scene it
    /// was drawn on. Before it is dropped, off the scene.
    pub fn release<D: Device>(&self, gpu: &mut SceneGpu<D>, device: &mut D) {
        if let Some(own) = &self.sprites {
            own.uploads.destroy(device, &mut gpu.textures);
        }
    }
}

/// Makes the [`HudPart`]s of a beatmap and skin, off the hot paths.
pub struct HudMaker {
    registry: Arc<FontRegistry>,
    skins: SkinChain,
    windows: slam_osu::hit_windows::HitWindows,
    meter_hiding: slam_play::hit_error::SpinnerHiding,
    song_progress: slam_play::song_progress::SongProgress,
    beatmap: BeatmapTexts,
    key_overlay: Option<slam_play::key_overlay::KeyStyle>,
    interface_scale: f32,
    animations: bool,
    config: TextureLoaderConfig,
}

impl HudMaker {
    /// The view of `layout`, and its skip button.
    fn view(
        &self,
        layout: &[LayoutElement],
        labels: &HudLabels,
    ) -> (HudView, Option<LayoutElement>) {
        // Each element grows about its anchor (ADR-0118).
        let layout: Vec<LayoutElement> = layout
            .iter()
            .map(|element| element.scaled_by(self.interface_scale))
            .collect();
        let hud = HudView::new(
            Arc::clone(&self.registry),
            labels,
            HudSetup {
                layout: &layout,
                windows: &self.windows,
                meter_hiding: &self.meter_hiding,
                song_progress: self.song_progress,
                key_overlay: self.key_overlay,
                beatmap: &self.beatmap,
                interface_scale: self.interface_scale,
                animations: self.animations,
            },
        );
        let skip = layout
            .into_iter()
            .find(|e| e.component == ComponentKind::SkipButton);
        (hud, skip)
    }

    /// The HUD of `layout`, whose own sprites are in `sprites` (ADR-0196). A layout whose
    /// sprites cannot be requested draws from the skin.
    pub fn part(
        &self,
        layout: &[LayoutElement],
        sprites: Option<&Path>,
        labels: &HudLabels,
    ) -> HudPart {
        let (hud, skip_element) = self.view(layout, labels);
        let sprites = layout
            .iter()
            .any(|e| {
                e.sprite.is_some()
                    || slam_play::hud::is_sprite(&e.component)
                    || slam_play::hud::takes_circle_digits(e)
            })
            .then(|| self.own_sprites(layout, sprites))
            .and_then(|own| {
                own.inspect_err(|e| tracing::warn!("hud: own sprites: {e}"))
                    .ok()
            });
        HudPart {
            hud,
            skip_element,
            sprites,
        }
    }

    fn own_sprites(
        &self,
        layout: &[LayoutElement],
        sprites: Option<&Path>,
    ) -> Result<OwnSprites, String> {
        let limits = self.config.image_limits();
        let layers = hud_layers(
            layout,
            sprites,
            slam_play::session::skin_image_check(limits),
        );
        let (mut requests, uploads) = texture_loader(&self.config).map_err(|e| e.to_string())?;
        let sprites =
            slam_play::session::HudSprites::request(&self.skins, &layers, &mut requests, limits)
                .map_err(|e| e.to_string())?;
        Ok(OwnSprites {
            requests,
            uploads,
            sprites,
        })
    }
}

/// Reads and builds a play of `map`: beatmap, skins, hitsounds, visuals, slider meshes, and
/// a texture loader of its own that starts loading the play's images. Call it off the hot
/// paths; `limits` are the draw device's.
pub fn prepare(
    map: &Path,
    settings: &PlaySettings,
    limits: Limits,
    registry: Arc<FontRegistry>,
    labels: &HudLabels,
) -> Result<Prepared, String> {
    prepare_with_huds(map, settings, limits, registry, labels, false).map(|(play, _)| play)
}

/// [`prepare`], with the maker of other layouts' HUDs for its scene. `rating` calculates
/// the star rating even when the settings' layout does not show it.
pub fn prepare_with_huds(
    map: &Path,
    settings: &PlaySettings,
    limits: Limits,
    registry: Arc<FontRegistry>,
    labels: &HudLabels,
    rating: bool,
) -> Result<(Prepared, HudMaker), String> {
    let config = TextureLoaderConfig {
        request_capacity: TEXTURE_REQUEST_CAPACITY,
        max_textures: TEXTURE_REQUEST_CAPACITY as u32,
        ..TextureLoaderConfig::new(limits)
    };
    let mut loaded = load(map, settings, rating)?;
    // Images that do not decode are missing to every lookup below (ADR-0110).
    // `beatmap_skin` itself only gives combo colours and samples.
    loaded
        .skins
        .set_image_check(slam_play::session::skin_image_check(config.image_limits()));
    let mods = &loaded.mods;
    let beatmap = &loaded.beatmap;

    let mut cache = SampleCache::new(settings.sample_rate, CHANNELS);
    let sample_skins = SampleSkins {
        // Like lazer's `AllowSampleLookup`, disabled beatmap hitsounds drop the whole
        // beatmap skin from the sample lookup.
        beatmap: settings.beatmap_hitsounds.then_some(&loaded.beatmap_skin),
        chain: &loaded.skins,
    };
    let hitsounds = Hitsounds::new(beatmap, sample_skins, &mut cache);
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/FailAnimationContainer.cs (load)
    let fail_sound = slam_play::hitsounds::effect("Gameplay/failsound", sample_skins, &mut cache);
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/PlayerLoader.cs (load)
    // `Gameplay/restart`, legacy `pause-retry-click`; without either, the client's
    // confirming click from the built-in skin (ADR-0164).
    let restart_sound = [
        "Gameplay/restart",
        "pause-retry-click",
        "click-short-confirm",
    ]
    .into_iter()
    .find_map(|name| slam_play::hitsounds::effect(name, sample_skins, &mut cache));
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/ComboEffects.cs (load)
    let combo_break = slam_play::hitsounds::effect("Gameplay/combobreak", sample_skins, &mut cache);
    let combo_burst_samples = slam_play::combo_burst::ComboBurstSamples::load(
        sample_skins,
        &mut cache,
        settings.combo_bursts,
    );
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs (load)
    let pause_loop = slam_play::hitsounds::effect("Gameplay/pause-loop", sample_skins, &mut cache);
    let sounds = GameplaySounds::new(
        beatmap,
        hitsounds,
        SoundSettings {
            positional_level: settings.positional_hitsounds_level,
            always_play_first_combo_break: settings.always_play_first_combo_break,
            ..SoundSettings::for_mods(mods)
        },
    )
    .with_fail_sound(fail_sound)
    .with_restart_sound(restart_sound)
    .with_combo_break_sound(combo_break)
    .with_combo_burst_samples(combo_burst_samples)
    .with_pause_loop(pause_loop)
    .with_service_sounds(service_samples(sample_skins, &mut cache));
    let circle_mods = CircleMods::new(mods);
    let windows = slam_osu::hit_windows::HitWindows::new(beatmap.difficulty.overall_difficulty);
    let cursor_scale = CursorScale::new(
        settings.cursor_size,
        settings.auto_cursor_size,
        beatmap.difficulty.circle_size,
    );
    let circle_settings = CircleSettings {
        beatmap_colours: settings.beatmap_colours,
        ..CircleSettings::default()
    };
    let view = PlayView {
        circles: HitCircles {
            visuals: CircleVisuals::new(
                beatmap,
                circle_mods,
                circle_settings,
                Some(&loaded.beatmap_skin),
                &loaded.skins,
            ),
            style: CircleStyle::new(circle_mods, &windows, &loaded.skins)
                .with_hit_animations(settings.hit_animations),
            config: CircleSkinConfig::new(&loaded.skins),
            kiai: slam_play::kiai::KiaiFlash::new(&beatmap.control_points),
        },
        sliders: HitSliders {
            visuals: SliderVisuals::new(
                beatmap,
                circle_mods,
                circle_settings,
                Some(&loaded.beatmap_skin),
                &loaded.skins,
            ),
            snaking: settings.snaking,
            arrows: ArrowStyle::new(&loaded.skins),
            ball: BallStyle::new(&loaded.skins),
        },
        spinners: HitSpinners {
            visuals: SpinnerVisuals::new(beatmap),
            style: SpinnerStyle::new(circle_mods, &loaded.skins),
        },
        // Ported from osu!lazer 2026.1223.1-lazer: osu.Game.Rulesets.Osu/Mods/OsuModMagnetised.cs, OsuModRepel.cs (ApplyToDrawableRuleset)
        // Magnetised and Repel hide the follow points: the objects move.
        follow_points: if circle_mods.hides_follow_points() {
            slam_play::follow_points::FollowPoints::default()
        } else {
            slam_play::follow_points::FollowPoints::new(beatmap)
        },
        judgements: JudgementView::new(
            beatmap,
            circle_mods,
            circle_settings,
            Some(&loaded.beatmap_skin),
            &loaded.skins,
            settings.hit_lighting,
        ),
        cursor: CursorView::new(settings.cursor_trail, cursor_scale)
            .with_slam(settings.cursor_style == CursorStyle::Slam),
        resume: slam_play::resume::ResumeView::new(settings.cursor_trail, cursor_scale)
            .with_slam(settings.cursor_style == CursorStyle::Slam),
        smoke: slam_play::smoke::SmokeView::new(),
        ripples: settings.cursor_ripple,
        particles: slam_play::particles::CursorParticles::default(),
        cover: slam_play::mod_cover::ModCover::new(beatmap, mods),
        no_scope: slam_play::no_scope::NoScope::new(beatmap, mods),
        bubbles: mods
            .mods()
            .iter()
            .any(|m| matches!(m, slam_osu::Mod::Bubbles))
            .then(|| slam_play::bubbles::BubbleSource::new(beatmap).map(|s| s.looks))
            .flatten(),
        bloom: slam_play::bloom::Bloom::new(mods),
    };

    let (mut requests, uploads): (TextureRequests, TextureUploads) =
        texture_loader(&config).map_err(|e| e.to_string())?;
    let layers = hud_layers(
        &settings.hud_layout,
        settings.hud_sprites.as_deref(),
        slam_play::session::skin_image_check(config.image_limits()),
    );
    let textures =
        PlayTextures::request(&loaded.skins, &layers, &mut requests, config.image_limits())
            .map_err(|e| e.to_string())?;
    let background_name = loaded.background.as_ref().map(|(name, _)| name.clone());
    // The background is optional: a refused request plays without it.
    let background = loaded.background.and_then(|(name, bytes)| {
        requests
            .load(bytes, TextureKind::Standalone)
            .inspect_err(|e| tracing::warn!("background {name}: {e}"))
            .ok()
    });
    // In place of a missing or broken one, as lazer's `BeatmapBackground` falls back to
    // `Backgrounds/bg1` (ADR-0076).
    let default_background = requests
        .load_pixels(
            slam_play::background::default_image(),
            TextureKind::Standalone,
        )
        .inspect_err(|e| tracing::warn!("default background: {}", e.reason))
        .ok();
    let glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits))
        .map_err(|e| e.to_string())?;
    let mut menu = MenuView::new(Arc::clone(&registry), &labels.menu);
    menu.set_song_details(&loaded.song_details);
    let menu_glyphs = menu.max_glyphs();
    let break_countdown =
        slam_play::break_countdown::BreakCountdownView::new(Arc::clone(&registry));
    let practice = slam_play::practice_view::PracticeView::new(
        Arc::clone(&registry),
        &labels.practice,
        slam_play::practice_view::PracticeStrip::new(beatmap),
    );
    let maker = HudMaker {
        registry,
        windows,
        meter_hiding: slam_play::hit_error::SpinnerHiding::new(beatmap),
        song_progress: slam_play::song_progress::SongProgress::new(beatmap),
        beatmap: BeatmapTexts {
            info: labels.info.clone(),
            labels: labels.attributes.clone(),
            values: loaded.attributes,
            mods: hud_mods(&loaded.mods),
            player: labels.guest.clone(),
            scores: board_scores(settings, &loaded.beatmap_hash, &labels.guest),
            watched: loaded.mods.is_autoplay(),
        },
        key_overlay: settings.key_overlay,
        interface_scale: settings.game_scale,
        animations: settings.hud_animations,
        skins: loaded.skins,
        config,
    };
    let (hud, skip_element) = maker.view(&settings.hud_layout, labels);
    // The layout decides how much text the HUD draws.
    let text_room = MAX_GLYPH_SPRITES.max(hud.max_glyphs());
    let cinema = loaded.mods.is_cinema();
    let scene = PlayScene {
        requests,
        uploads,
        textures,
        glyphs,
        view,
        hud,
        background,
        default_background,
        // Ported from osu!lazer 2026.1223.1-lazer: osu.Game/Rulesets/Mods/ModCinema.cs (ApplyToPlayer)
        // Cinema ignores the player's dim.
        background_view: BackgroundView::new(BackgroundSettings {
            dim_level: if cinema { 0.0 } else { settings.dim },
            ..BackgroundSettings::default()
        }),
        cinema,
        batch: SpriteBatch::with_capacity(
            MAX_SPRITES
                + slam_play::smoke::MAX_SMOKE_POINTS
                + slam_play::combo_burst::MAX_BURST_SPRITES
                + slam_play::mod_cover::MAX_COVER_SPRITES,
        ),
        bodies: SliderBodies::new(),
        meshes: SliderVisuals::meshes(beatmap),
        objects: beatmap.hit_objects.len(),
        text: SpriteBatch::with_capacity(text_room),
        text_room,
        cursor: SpriteBatch::with_capacity(
            MAX_CURSOR_SPRITES
                + MAX_TARGET_SPRITES
                + slam_play::ripple::MAX_RIPPLE_SPRITES
                + slam_play::particles::MAX_PARTICLE_SPRITES,
        ),
        cursor_shapes: ShapeBatch::with_capacity(
            2 * MAX_CURSOR_SHAPES + slam_play::ripple::MAX_RIPPLE_SPRITES,
        ),
        hud_shapes: ShapeBatch::with_capacity(slam_play::skip::MAX_SKIP_SHAPES + 1),
        cover_shapes: ShapeBatch::with_capacity(1),
        bubble_shapes: ShapeBatch::with_capacity(slam_play::bubbles::MAX_BUBBLE_SHAPES),
        bubbles_at: 0,
        cursor_style: settings.cursor_style,
        cursor_theme: Theme::new(settings.cursor_scheme, 1.0),
        menu,
        menu_shapes: ShapeBatch::with_capacity(
            MAX_MENU_SPRITES
                + slam_play::break_countdown::MAX_BREAK_SHAPES
                + slam_play::practice_view::MAX_PRACTICE_SHAPES,
        ),
        menu_text: SpriteBatch::with_capacity(
            menu_glyphs.max(MAX_GLYPH_SPRITES)
                + MAX_FPS_GLYPHS
                + slam_play::break_countdown::MAX_BREAK_GLYPHS
                + slam_play::practice_view::MAX_PRACTICE_GLYPHS,
        ),
        stats: PlayfieldStats::default(),
        break_countdown,
        practice,
        resolved: Box::default(),
        resolved_at: None,
        service: settings.service,
        gamma: settings.gamma as f32,
        reveal: (1.0, 1.0),
        hud_hidden: 0.0,
        exit: 0.0,
        border: crate::settings::PlayfieldBorder::None,
        object_radius: beatmap.hit_objects.first().map_or(32.0, |object| {
            slam_osu::objects::OBJECT_RADIUS * object.defaults.scale
        }),
        skip_element,
        own_sprites: None,
        skip_style: settings.skip_style,
        menu_placement: slam_play::menu_overlay::MenuPlacement::from_section(
            &settings.pause_layout,
        ),
    };
    let prepared = Prepared {
        audio: loaded.audio,
        sounds,
        scene,
        background_name,
        beatmap: loaded.beatmap,
        mods: loaded.mods,
        beatmap_hash: loaded.beatmap_hash,
        beatmap_bytes: loaded.beatmap_bytes,
        shows_pp: settings
            .hud_layout
            .iter()
            .any(|e| e.component == ComponentKind::PpCounter),
        live_pp: None,
    };
    Ok((prepared, maker))
}

/// The SLAM overlay blurs the actual composed gameplay scene, including slider bodies
/// and the HUD. Targets are prepared on scene creation or resize, as for slider prepasses.
struct PauseBackdrop<D: Device> {
    blur: slam_render::blur::Blur<D>,
    renderer: SpriteRenderer<D>,
    batch: SpriteBatch,
    target: Option<D::RenderTarget>,
    size: Extent,
}

impl<D: Device> PauseBackdrop<D> {
    fn new(device: &mut D) -> Result<Self, DeviceError> {
        let blur = slam_render::blur::Blur::new(device)?;
        let renderer = match SpriteRenderer::new(device, DEFAULT_SLOTS) {
            Ok(renderer) => renderer,
            Err(error) => {
                blur.destroy(device);
                return Err(error);
            }
        };
        Ok(Self {
            blur,
            renderer,
            batch: SpriteBatch::with_capacity(2),
            target: None,
            size: Extent::new(0, 0),
        })
    }

    fn blur_size(size: Extent) -> Extent {
        Extent::new(size.width.div_ceil(4), size.height.div_ceil(4))
    }

    fn resize(&mut self, device: &mut D, size: Extent) {
        if self.size == size {
            return;
        }
        self.size = size;
        if let Some(target) = self.target.take() {
            device.destroy_render_target(target);
        }
        if size.is_empty() {
            return;
        }
        let Ok(target) = device.create_render_target(&RenderTargetDesc {
            size,
            format: TextureFormat::Rgba8,
        }) else {
            return;
        };
        // Prime blur and composite buffers on the same resize, outside repeated pause draws.
        device.begin_pass(Some(&target), Some(Color::BLACK));
        let source = device.render_target_texture(&target);
        let mut prepared = self
            .blur
            .run(
                device,
                source,
                slam_render::atlas::UvRect::FULL,
                Self::blur_size(size),
                0.0,
            )
            .is_ok();
        self.batch.clear();
        let mut sprite = Sprite::new(
            TextureId(0),
            slam_render::atlas::UvRect::FULL,
            [0.0, 0.0],
            [size.width as f32, size.height as f32],
        );
        sprite.blend = Blend::Replace;
        self.batch.push(&sprite);
        self.batch.push(&sprite);
        self.renderer.begin_frame();
        for _ in 0..DEFAULT_SLOTS {
            prepared &= self
                .renderer
                .upload(device, &self.batch, &Projection::pixels(size), |_| {
                    Some(source)
                })
                .is_ok();
        }
        device.begin_pass(None, None);
        if prepared {
            self.target = Some(target);
        } else {
            device.destroy_render_target(target);
        }
    }

    /// Draws the target's picture on `surface` (`None`: the window's), blurred by `radius` crossfaded by
    /// `amount`, at `gamma` (ADR-0246).
    fn composite(
        &mut self,
        device: &mut D,
        surface: Option<&D::RenderTarget>,
        radius: f32,
        amount: f32,
        gamma: f32,
    ) {
        let Some(target) = &self.target else { return };
        let source = device.render_target_texture(target);
        let blurred = radius > 0.0
            && self
                .blur
                .run(
                    device,
                    source,
                    slam_render::atlas::UvRect::FULL,
                    Self::blur_size(self.size),
                    radius / 4.0,
                )
                .is_ok();
        device.begin_pass(surface, None);
        let softened = blurred
            .then(|| self.blur.result(device))
            .flatten()
            .unwrap_or(source);
        self.batch.clear();
        let mut sprite = Sprite::new(
            TextureId(0),
            slam_render::atlas::UvRect::FULL,
            [0.0, 0.0],
            [self.size.width as f32, self.size.height as f32],
        );
        sprite.blend = Blend::Replace;
        self.batch.push(&sprite);
        // The small blur target itself softens the image, so crossfade from the sharp
        // image to avoid a visible step at the start and end of the pause animation.
        if blurred {
            sprite.texture = TextureId(1);
            sprite.blend = Blend::Alpha;
            sprite.colour.a = amount;
            self.batch.push(&sprite);
        }
        self.renderer.begin_frame();
        let _ = self.renderer.draw(
            device,
            &self.batch,
            &Projection::pixels(self.size).with_gamma(gamma),
            |id| Some(if id == TextureId(0) { source } else { softened }),
        );
    }

    fn destroy(self, device: &mut D) {
        self.blur.destroy(device);
        self.renderer.destroy(device);
        if let Some(target) = self.target {
            device.destroy_render_target(target);
        }
    }
}

/// The GPU resources of a play, made by [`PlayScene::start`] and destroyed by
/// [`SceneGpu::destroy`]. The draw thread keeps them beside the scene, so the scene
/// (made by the loader and passed through the update thread) does not name the render
/// backend.
pub struct SceneGpu<D: Device> {
    textures: Textures<D::Texture>,
    renderer: SpriteRenderer<D>,
    /// Draws MSDF glyphs.
    text_renderer: SpriteRenderer<D>,
    /// Draws the menus' and the FPS counter's shapes (ADR-0116).
    shape_renderer: SpriteRenderer<D>,
    sliders: SliderRenderer<D>,
    /// Slider body meshes on the GPU, by object index.
    slider_buffers: Vec<Option<SliderBuffer<D>>>,
    pause_backdrop: Option<PauseBackdrop<D>>,
}

/// The draw side of a play: its textures, glyphs, views and sprite batches.
pub struct PlayScene {
    /// Kept while the loader may still load the play's images.
    requests: TextureRequests,
    uploads: TextureUploads,
    textures: PlayTextures,
    glyphs: GlyphCache,
    view: PlayView,
    hud: HudView,
    /// The beatmap's background, if it has one.
    background: Option<TextureHandle>,
    /// SLAM's own background, drawn when the beatmap's is missing or failed (ADR-0076).
    default_background: Option<TextureHandle>,
    background_view: BackgroundView,
    /// Cinema: only the background, the skip button and the menus are drawn (lazer hides the
    /// playfield, the HUD and the break overlay).
    cinema: bool,
    /// The background, the playfield and the HUD's shapes.
    batch: SpriteBatch,
    /// Slider bodies between the sprites of `batch`.
    bodies: SliderBodies,
    /// Slider body meshes by object index, uploaded at `start`.
    meshes: Vec<(u32, SliderMesh)>,
    /// Number of objects in the beatmap.
    objects: usize,
    /// The HUD's text.
    text: SpriteBatch,
    /// The quads `text` has room for.
    text_room: usize,
    /// The cursor, on top of the HUD.
    cursor: SpriteBatch,
    /// SLAM's cursors, drawn over `cursor` with the cursor style `slam` (ADR-0124).
    cursor_shapes: ShapeBatch,
    /// The skip button's plates and the skip's dip, between the sprites and the HUD's text
    /// (ADR-0160).
    hud_shapes: ShapeBatch,
    /// The restart's black (ADR-0164): over the HUD's text, under the cursor, outside the
    /// fail layer.
    cover_shapes: ShapeBatch,
    /// Bubbles' bubbles, over the playfield and under the HUD (ADR-0300).
    bubble_shapes: ShapeBatch,
    /// Where in `batch` the playfield ends and the bubbles go.
    bubbles_at: u32,
    cursor_style: CursorStyle,
    cursor_theme: Theme,
    /// The pause and fail menus, on top of everything (ADR-0052).
    menu: MenuView,
    menu_shapes: ShapeBatch,
    menu_text: SpriteBatch,
    /// The playfield batch's figures of the last frame, for the console report.
    stats: PlayfieldStats,
    /// The layout's skip button as drawn, for clicks on the update side (ADR-0141).
    skip_element: Option<LayoutElement>,
    /// The sprites of a layout put in by [`PlayScene::swap_hud`]; `None`: `textures`' own.
    own_sprites: Option<OwnSprites>,
    /// How the skip button looks, as set (ADR-0160).
    skip_style: slam_play::skip::SkipStyle,
    /// Where the layout puts the pause and fail menus' parts (ADR-0199).
    menu_placement: slam_play::menu_overlay::MenuPlacement,
    /// The time left in a break (ADR-0142).
    break_countdown: slam_play::break_countdown::BreakCountdownView,
    /// The practice bar (ADR-0262).
    practice: slam_play::practice_view::PracticeView,
    /// The textures uploaded so far, resolved again only when an upload changed one: they
    /// are dozens of kilobytes with the skin's animations and fonts.
    resolved: Box<slam_play::session::FrameTextures>,
    /// What `resolved` was made at: the revisions of `uploads` and of the own sprites'.
    /// `None` makes it again.
    resolved_at: Option<(u64, Option<u64>)>,
    /// Which service elements the play shows (ADR-0142).
    service: slam_play::service::ServiceOptions,
    /// Gamma of the play's picture (ADR-0246), applied to it whole once it is drawn.
    gamma: f32,
    /// How far the play has risen from black and its HUD faded in (ADR-0246), `1.0`
    /// each when shown whole, as screenshots draw it.
    reveal: (f32, f32),
    /// How far the player hid the HUD with its key, 0 to 1.
    hud_hidden: f32,
    /// How far the play has gone out, 0 to 1, after the player left it from its menu
    /// (ADR-0249): the menu and the HUD go, the picture goes to black.
    exit: f32,
    /// The line round the playfield (ADR-0261), and the radius of the beatmap's circles, which
    /// it keeps clear of.
    border: crate::settings::PlayfieldBorder,
    object_radius: f32,
}

/// What the last frame drew of the playfield batch (background, objects, HUD shapes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayfieldStats {
    pub sprites: SpriteStats,
    pub slider_bodies: u32,
}

impl PlayScene {
    /// The background starts at its dim, without the fade from white (ADR-0191).
    pub(crate) fn settle_background(&mut self) {
        self.background_view.settle();
    }

    /// The background shows whole at any time, without fades: the scene is drawn at times
    /// that jump.
    pub(crate) fn hold_background(&mut self) {
        self.background_view.hold();
    }

    /// Loads `part`'s images and glyphs behind the HUD shown; whether they are all in.
    pub fn warm_hud<D: Device>(
        &mut self,
        part: &mut HudPart,
        r: &mut SceneGpu<D>,
        device: &mut D,
    ) -> bool {
        let sprites = part.sprites.as_mut().is_none_or(|own| {
            own.uploads.process(device, &mut r.textures);
            own.requests.all_finished(&own.uploads)
        });
        let glyphs = part.hud.request_glyphs(&mut self.glyphs);
        self.glyphs.process(device, &mut r.textures);
        sprites && glyphs == 0
    }

    /// Takes the places of the elements of `layout`, the one the HUD was made of, at the
    /// interface scale `factor` ([`HudView::place`]).
    pub fn place_hud(&mut self, layout: &[LayoutElement], factor: f32) {
        self.hud.place(layout, factor);
    }

    /// Where the HUD's elements were drawn last.
    pub fn drawn_hud(&self) -> impl Iterator<Item = slam_play::hud::DrawnElement> + '_ {
        self.hud.drawn(&self.resolved.hud)
    }

    /// Swaps the HUD with `part`'s: the scene shows it from the next draw, and `part` keeps
    /// the one before. Navigation: may grow the text batch.
    pub fn swap_hud(&mut self, part: &mut HudPart) {
        std::mem::swap(&mut self.hud, &mut part.hud);
        std::mem::swap(&mut self.skip_element, &mut part.skip_element);
        std::mem::swap(&mut self.own_sprites, &mut part.sprites);
        self.resolved_at = None;
        self.hud.settle();
        if self.hud.max_glyphs() > self.text_room {
            self.text_room = self.hud.max_glyphs();
            self.text = SpriteBatch::with_capacity(self.text_room);
        }
    }

    /// Shows or hides the table of scores.
    pub fn show_leaderboard(&mut self, show: bool) {
        self.hud.show_leaderboard(show);
    }

    /// The HUD goes on from the play's state instead of animating in (ADR-0202).
    pub(crate) fn settle_hud(&mut self) {
        self.hud.settle();
    }

    /// The background dim the scene was prepared with.
    #[cfg(test)]
    pub(crate) fn dim(&self) -> f64 {
        self.background_view.settings().dim_level
    }

    /// The views the scene was prepared with.
    #[cfg(test)]
    pub(crate) fn view(&self) -> &PlayView {
        &self.view
    }

    /// Makes the play's GPU resources on the draw thread and waits up to `glyph_wait` for
    /// the HUD's glyphs and those of `fps`, the counter the play draws (a glyph takes
    /// several frames to appear; late ones show when ready). Navigation: allocates and
    /// uploads.
    pub fn start<D: Device>(
        &mut self,
        device: &mut D,
        glyph_wait: Duration,
        fps: Option<&FpsOverlay>,
    ) -> SceneGpu<D> {
        // The device made these with the same context before; failing now is a driver
        // fault the application does not recover from.
        // Three draws a frame (playfield and HUD, cursor, menu), each with its spare slots;
        // two of text (HUD, menu).
        let renderer = SpriteRenderer::new(device, 3 * DEFAULT_SLOTS).expect("renderer");
        let text_renderer =
            SpriteRenderer::with_shader(device, 2 * DEFAULT_SLOTS, &shaders::MSDF).expect("text");
        let shape_renderer = SpriteRenderer::with_layout(
            device,
            2 * DEFAULT_SLOTS,
            &shaders::UI_SHAPE,
            SHAPE_LAYOUT,
        )
        .expect("shape renderer");
        let mut sliders = SliderRenderer::new(device, MAX_LIVE_SLIDERS).expect("slider renderer");
        let mut slider_buffers: Vec<_> = (0..self.objects).map(|_| None).collect();
        for (index, mesh) in &self.meshes {
            // A slider that fails to upload is drawn without its body.
            match sliders.upload(device, mesh) {
                Ok(buffer) => slider_buffers[*index as usize] = buffer,
                Err(e) => tracing::warn!("slider {index}: {e}"),
            }
        }
        let mut textures = Textures::with_capacity(MAX_TEXTURES);
        let deadline = Instant::now() + glyph_wait;
        let window = device.begin_pass(None, None);
        while self.hud.request_glyphs(&mut self.glyphs)
            + self.menu.request_glyphs(&mut self.glyphs)
            + self.break_countdown.request_glyphs(
                &mut self.glyphs,
                window.width as f32,
                window.height as f32,
            )
            + fps.map_or(0, |overlay| overlay.request_glyphs(&mut self.glyphs))
            + self.practice.request_glyphs(
                &mut self.glyphs,
                window.width as f32,
                window.height as f32,
            )
            > 0
            && Instant::now() < deadline
        {
            self.glyphs.process(device, &mut textures);
            std::thread::sleep(Duration::from_millis(1));
        }
        let size = device.begin_pass(None, None);
        let mut pause_backdrop = PauseBackdrop::new(device).ok();
        if let Some(backdrop) = &mut pause_backdrop {
            backdrop.resize(device, size);
        }
        SceneGpu {
            textures,
            renderer,
            text_renderer,
            shape_renderer,
            sliders,
            slider_buffers,
            pause_backdrop,
        }
    }

    /// Sets how far the next draws rise from black (`scene`) and show the HUD (`hud`),
    /// each `0.0..=1.0`, as the play opens (ADR-0246).
    pub fn set_reveal(&mut self, scene: f32, hud: f32) {
        self.reveal = (scene.clamp(0.0, 1.0), hud.clamp(0.0, 1.0));
    }

    /// Sets how far the player hid the HUD with its key (Shift+Tab), 0 to 1; the skip
    /// button stays.
    pub fn set_hud_hidden(&mut self, hidden: f32) {
        self.hud_hidden = hidden.clamp(0.0, 1.0);
    }

    /// Sets the line round the playfield.
    pub fn set_border(&mut self, border: crate::settings::PlayfieldBorder) {
        self.border = border;
    }

    /// How far the play has gone out after the player left it (ADR-0249), 0 to 1.
    pub fn set_exit(&mut self, exit: f32) {
        self.exit = exit.clamp(0.0, 1.0);
    }

    /// Draws the play with `r`, the resources its [`PlayScene::start`] made, into the
    /// frame `device` began at `size`, with the FPS counter `fps` on top (ADR-0060). The
    /// player's cursor is drawn at `pointer`, the pointer's freshest position in pixels,
    /// when known (ADR-0162).
    #[allow(clippy::too_many_arguments)]
    pub fn draw<D: Device>(
        &mut self,
        r: &mut SceneGpu<D>,
        device: &mut D,
        size: Extent,
        now_ns: u64,
        snapshot: &PlaySnapshot,
        pointer: Option<[f32; 2]>,
        fps: Option<&FpsView>,
        over_layer: bool,
    ) {
        self.draw_on(
            r, device, None, size, now_ns, snapshot, pointer, fps, over_layer,
        );
    }

    /// Draws the whole play, HUD included, into `target` of `size` pixels as it would fill
    /// a window of that size, and targets the surface again: the HUD layouts' pictures
    /// (ADR-0252).
    pub fn draw_into<D: Device>(
        &mut self,
        r: &mut SceneGpu<D>,
        device: &mut D,
        target: &D::RenderTarget,
        size: Extent,
        now_ns: u64,
        snapshot: &PlaySnapshot,
    ) {
        device.begin_pass(Some(target), Some(Color::BLACK));
        self.draw_on(
            r,
            device,
            Some(target),
            size,
            now_ns,
            snapshot,
            None,
            None,
            false,
        );
        device.begin_pass(None, None);
    }

    /// Takes the textures and glyphs that came in, and lays the HUD out for a window of
    /// `size`.
    fn resolve_hud<D: Device>(
        &mut self,
        r: &mut SceneGpu<D>,
        device: &mut D,
        size: Extent,
        now_ns: u64,
        snapshot: &PlaySnapshot,
        skip: slam_play::skip::SkipStyle,
    ) {
        self.uploads.process(device, &mut r.textures);
        self.glyphs.process(device, &mut r.textures);
        if let Some(own) = &mut self.own_sprites {
            own.uploads.process(device, &mut r.textures);
        }
        self.resolve_textures();
        // Resolve before any HUD drawing, including the first frame after a reskin.
        self.hud.set_skip_style(skip);
        self.hud.update(
            size.width as f32,
            size.height as f32,
            &snapshot.hud,
            snapshot.offset_panel.offset_ms,
        );
        self.hud.animate(snapshot, now_ns);
    }

    /// Brings `resolved` up to date with the uploads. Does not allocate.
    fn resolve_textures(&mut self) {
        let own = self.own_sprites.as_ref();
        let at = (self.uploads.revision(), own.map(|o| o.uploads.revision()));
        if self.resolved_at == Some(at) {
            return;
        }
        *self.resolved = self.textures.resolve(&self.uploads);
        if let Some(own) = own {
            own.sprites.resolve_into(&own.uploads, &mut self.resolved);
        }
        self.resolved_at = Some(at);
    }

    /// Lays the HUD out without drawing it, for [`PlayScene::drawn_hud`].
    pub(crate) fn lay_out_hud<D: Device>(
        &mut self,
        r: &mut SceneGpu<D>,
        device: &mut D,
        size: Extent,
        now_ns: u64,
        snapshot: &PlaySnapshot,
    ) {
        let skip = slam_play::skip::SkipStyle::Skin;
        self.resolve_hud(r, device, size, now_ns, snapshot, skip);
    }

    /// Draws the HUD and nothing else into `target`, over `clear` or what is there, and
    /// targets the surface again.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_hud_alone<D: Device>(
        &mut self,
        r: &mut SceneGpu<D>,
        device: &mut D,
        target: &D::RenderTarget,
        clear: Option<Color>,
        size: Extent,
        now_ns: u64,
        snapshot: &PlaySnapshot,
    ) {
        // The other styles have a place of their own on the screen, whatever the element's.
        let skip = slam_play::skip::SkipStyle::Skin;
        self.resolve_hud(r, device, size, now_ns, snapshot, skip);
        self.hud.set_skip_only(false);
        let textures = &*self.resolved;
        self.batch.clear();
        self.text.clear();
        self.hud.push_shapes(
            &mut self.batch,
            snapshot,
            now_ns,
            textures.white,
            textures.meter.as_ref(),
            &textures.hud,
        );
        self.hud.push_text(
            &mut self.text,
            snapshot,
            now_ns,
            &mut self.glyphs,
            &textures.hud,
        );
        r.renderer.begin_frame();
        r.text_renderer.begin_frame();
        let gpu_textures = &r.textures;
        let texture = |id| gpu_textures.get(id);
        let projection = Projection::pixels(size);
        device.begin_pass(Some(target), clear);
        // A failed draw loses a picture of the list.
        let _ = r.renderer.draw(device, &self.batch, &projection, texture);
        let _ = r
            .text_renderer
            .draw(device, &self.text, &projection, texture);
        device.begin_pass(None, None);
    }

    /// [`PlayScene::draw`] on `surface`: a target whose pass has begun, or the window's.
    #[allow(clippy::too_many_arguments)]
    fn draw_on<D: Device>(
        &mut self,
        r: &mut SceneGpu<D>,
        device: &mut D,
        surface: Option<&D::RenderTarget>,
        size: Extent,
        now_ns: u64,
        snapshot: &PlaySnapshot,
        pointer: Option<[f32; 2]>,
        fps: Option<&FpsView>,
        over_layer: bool,
    ) {
        self.resolve_hud(r, device, size, now_ns, snapshot, self.skip_style());
        let textures = &*self.resolved;
        let (width, height) = (size.width as f32, size.height as f32);
        let layout = PlayfieldLayout::new(width, height);
        self.menu.update(width, height, &snapshot.menu);
        self.batch.clear();
        self.text.clear();
        self.cursor.clear();
        self.cursor_shapes.clear();
        self.hud_shapes.clear();
        self.cover_shapes.clear();
        self.bubble_shapes.clear();
        self.menu_shapes.clear();
        self.menu_text.clear();
        let background = slam_play::background::shown_region(
            self.background.map(|h| self.uploads.get(h)),
            self.default_background.map(|h| self.uploads.get(h)),
        );
        let time = snapshot.time_at(now_ns);
        let fail = FailFrame::new(snapshot.fail, time, now_ns, width, height);
        self.background_view.push(
            &mut self.batch,
            [width, height],
            snapshot,
            now_ns,
            background,
            over_layer,
        );
        // The game layer: everything up to the menus (lazer's `FailAnimationContainer`
        // content), with a black box behind it once the play fails.
        let layer_first = self.batch.len();
        if let Some(fail) = &fail {
            let grey = fail.background_grey;
            self.batch
                .transform_from(0, &Affine::IDENTITY, [grey, grey, grey, 1.0]);
            if let Some(white) = textures.white {
                let mut black = Sprite::new(white.texture, white.uv, [0.0, 0.0], [width, height]);
                black.colour = Color::BLACK;
                self.batch.push(&black);
            }
        }
        let cinema = self.cinema;
        if let Some(white) = textures.white.filter(|_| !cinema) {
            push_border(
                &mut self.batch,
                white,
                &layout,
                self.border,
                self.object_radius,
            );
        }
        if cinema {
            self.bodies.clear();
        } else {
            self.view.push(
                &mut self.batch,
                &mut self.bodies,
                &layout,
                snapshot,
                now_ns,
                textures,
            );
            self.view
                .push_bubbles(&mut self.bubble_shapes, &layout, snapshot, now_ns, textures);
            // The countdown, warning arrows and section pass or fail (ADR-0140), under the
            // HUD.
            slam_play::service::ServiceView::new(width, height).push(
                &mut self.batch,
                &snapshot.service,
                time,
                &textures.service,
            );
        }
        self.bubbles_at = self.batch.len() as u32;
        let hud_first = self.batch.len();
        // Lazer's player keeps the skip overlay outside the HUD that Cinema hides.
        self.hud.set_skip_only(cinema);
        self.hud.set_hidden(self.hud_hidden);
        self.hud.push_shapes(
            &mut self.batch,
            snapshot,
            now_ns,
            textures.white,
            textures.meter.as_ref(),
            &textures.hud,
        );
        self.hud
            .push_skip_shapes(&mut self.hud_shapes, snapshot, textures.white);
        let (risen, hud) = self.reveal;
        // Leaving, the HUD goes first.
        let exit = self.exit;
        let scatters = snapshot.menu.style == slam_play::menu_overlay::MenuStyle::Slam
            && snapshot.menu.full_motion
            && snapshot.menu.alpha.value_at(now_ns) > 0.0;
        self.menu.set_exit(if scatters { exit } else { 0.0 });
        let hud = hud * (1.0 - (exit * 3.0).min(1.0));
        if hud < 1.0 {
            // The HUD fades in as the play opens (ADR-0246).
            let fade = [1.0, 1.0, 1.0, hud];
            self.batch
                .transform_from(hud_first, &Affine::IDENTITY, fade);
            self.hud_shapes.transform_from(0, &Affine::IDENTITY, fade);
        }
        // The skip dips the picture to black around its seek (ADR-0160), under the HUD's
        // text; quick retry's hold and a restart cover the text too (ADR-0164).
        if let Some(white) = textures.white {
            let black = |alpha: f32| {
                slam_render::shape::Shape::new(
                    white.texture,
                    white.uv,
                    [0.0, 0.0],
                    [width, height],
                    Color {
                        a: alpha,
                        ..Color::BLACK
                    },
                )
            };
            if let Some(pressed) = snapshot.skip_dip_ns {
                let alpha = slam_play::skip::dip_alpha(now_ns.saturating_sub(pressed));
                if alpha > 0.0 {
                    self.hud_shapes.push_shape(&black(alpha));
                }
            }
            // The play rises from black as it opens (ADR-0246).
            // Leaving, it darkens as the song select comes over it (ADR-0249).
            let cover = slam_play::restart::cover_alpha(snapshot, now_ns)
                .max(1.0 - risen)
                .max(if scatters {
                    // SLAM's menu flies apart over the picture as it is.
                    0.0
                } else {
                    0.55 * (1.0 - (1.0 - exit) * (1.0 - exit))
                });
            if cover > 0.0 {
                self.cover_shapes.push_shape(&black(cover));
            }
        }
        self.hud.push_text(
            &mut self.text,
            snapshot,
            now_ns,
            &mut self.glyphs,
            &textures.hud,
        );
        if hud < 1.0 {
            self.text
                .transform_from(0, &Affine::IDENTITY, [1.0, 1.0, 1.0, hud]);
        }
        // The OS cursor stays with `system`: nothing of the cursor is drawn but the resume
        // overlay's target, which the player must click. Cinema draws no cursor.
        if cinema {
            // Lazer hides the cursor with the playfield.
        } else if self.cursor_style == CursorStyle::System {
            self.view
                .push_resume(&mut self.cursor, &layout, snapshot, now_ns, textures);
        } else {
            self.view.push_cursor(
                &mut self.cursor,
                &layout,
                snapshot,
                now_ns,
                pointer.map(|[x, y]| Vec2::new(x, y)),
                textures,
            );
            self.view.push_ripple_rings(
                &mut self.cursor_shapes,
                &layout,
                snapshot,
                now_ns,
                textures,
            );
            if self.cursor_style == CursorStyle::Slam {
                self.view.push_slam_cursors(
                    &mut self.cursor_shapes,
                    &self.cursor_theme,
                    textures.white,
                    self.view.cursor_tint(snapshot, now_ns),
                );
            }
        }
        let layer = fail.map_or(Affine::IDENTITY, |fail| fail.layer);
        let layer_tint = fail.map_or([1.0; 4], |fail| fail.layer_tint());
        if fail.is_some() {
            self.batch.transform_from(layer_first, &layer, layer_tint);
            self.text.transform_from(0, &layer, layer_tint);
            self.hud_shapes.transform_from(0, &layer, layer_tint);
            self.bubble_shapes.transform_from(0, &layer, layer_tint);
            self.cursor.transform_from(0, &layer, layer_tint);
            self.cursor_shapes.transform_from(0, &layer, layer_tint);
        }
        // The menus' glows pulse and sheens sweep with the frame's time (ADR-0123).
        let speed = f64::from(slam_ui::theme::Theme::default().effect_speed);
        let cycles = (now_ns as f64 / 1e9 * speed).rem_euclid(1024.0);
        self.menu_shapes.set_drift(cycles as f32);
        // The time left in a break, under the menus (ADR-0142).
        let stats = slam_play::break_countdown::BreakStats {
            accuracy: snapshot.hud.accuracy,
            combo: snapshot.hud.combo,
            misses: snapshot.hud.counts[3],
        };
        self.break_countdown
            .update(width, height, &snapshot.service, time, stats);
        if let Some(white) = textures.white.filter(|_| !cinema) {
            self.break_countdown.push_shapes(
                &mut self.menu_shapes,
                &snapshot.service,
                time,
                white,
                snapshot.menu.scheme,
                snapshot.menu.full_motion,
            );
        }
        if !cinema {
            self.break_countdown.push_text(
                &mut self.menu_text,
                &snapshot.service,
                time,
                &mut self.glyphs,
                snapshot.menu.scheme,
                snapshot.menu.full_motion,
            );
        }
        // Under the pause menu the countdown is gone: its texts would lie over the buttons.
        let paused = snapshot.menu.alpha.value_at(now_ns).clamp(0.0, 1.0);
        if paused > 0.0 {
            let tint = [1.0, 1.0, 1.0, 1.0 - paused];
            self.menu_shapes.transform_from(0, &Affine::IDENTITY, tint);
            self.menu_text.transform_from(0, &Affine::IDENTITY, tint);
        }
        if let Some(white) = textures.white {
            self.menu.push_shapes(
                &mut self.menu_shapes,
                &snapshot.menu,
                now_ns,
                white,
                &textures.pause,
            );
        }
        self.menu.push_text(
            &mut self.menu_text,
            &snapshot.menu,
            now_ns,
            &mut self.glyphs,
        );
        // The practice bar, over the play and the pause menu (ADR-0262); it goes with the
        // HUD when the player leaves.
        let practice = &snapshot.practice;
        let moves = snapshot.menu.full_motion;
        self.practice.update(
            width,
            height,
            practice,
            time,
            now_ns,
            snapshot.menu.practice_ns,
        );
        let under = (self.menu_shapes.len(), self.menu_text.len());
        if let Some(white) = textures.white {
            self.practice.push_shapes(
                &mut self.menu_shapes,
                practice,
                time,
                white,
                snapshot.menu.scheme,
                moves,
            );
        }
        self.practice.push_text(
            &mut self.menu_text,
            practice,
            &mut self.glyphs,
            snapshot.menu.scheme,
            moves,
        );
        if exit > 0.0 {
            let tint = [1.0, 1.0, 1.0, 1.0 - (exit * 3.0).min(1.0)];
            self.menu_shapes
                .transform_from(under.0, &Affine::IDENTITY, tint);
            self.menu_text
                .transform_from(under.1, &Affine::IDENTITY, tint);
        }
        // What the exit fades as a whole: all of the menu, but for the one that flies apart.
        let faded = if scatters {
            (self.menu_shapes.len(), self.menu_text.len())
        } else {
            (0, 0)
        };
        // Last: the counter is on top of the menus.
        if let Some(view) = fps {
            if let Some(white) = textures.white {
                view.push_shapes(&mut self.menu_shapes, &self.cursor_theme, white);
            }
            view.push_text(&mut self.menu_text, &mut self.glyphs);
        }
        // Leaving, the menu sinks back and fades as the picture goes (ADR-0249).
        if exit > 0.0 {
            let k = slam_ui::anim::ease_out_cubic((exit * 1.6).min(1.0));
            let map = Affine::about([width / 2.0, height / 2.0], 1.0 - 0.08 * k, 0.0, [0.0, 0.0]);
            let tint = [1.0, 1.0, 1.0, 1.0 - k];
            self.menu_shapes.transform_from(faded.0, &map, tint);
            self.menu_text.transform_from(faded.1, &map, tint);
        }
        r.renderer.begin_frame();
        r.text_renderer.begin_frame();
        r.shape_renderer.begin_frame();
        let gpu_textures = &r.textures;
        let projection = Projection::pixels(size);
        // A failed draw loses one frame; the next one tries again.
        let texture = |id| gpu_textures.get(id);
        let _ = r.sliders.begin_frame(device, size);
        let menu = &snapshot.menu;
        let amount =
            (menu.alpha.value_at(now_ns) * menu.placement.background.alpha).clamp(0.0, 1.0);
        let radius = if menu.style == slam_play::menu_overlay::MenuStyle::Slam
            && menu.placement.background.visible
        {
            menu.background_blur * amount * height / 768.0
        } else {
            0.0
        };
        // The play's picture goes through the backdrop's target when the pause blurs it or
        // when it takes a gamma (ADR-0246): the composite raises the finished picture.
        let graded = self.gamma != 1.0;
        // Another target's size stays out of the backdrop unless it needs it: a resize
        // makes targets again, and begins passes.
        if let Some(backdrop) = &mut r.pause_backdrop
            && (surface.is_none() || radius > 0.0 || graded)
        {
            backdrop.resize(device, size);
            if surface.is_some() {
                device.begin_pass(surface, None);
            }
        }
        let target = r.pause_backdrop.as_ref().and_then(|backdrop| {
            if radius > 0.0 || graded {
                backdrop.target.as_ref()
            } else {
                None
            }
        });
        if let Some(target) = target {
            device.begin_pass(Some(target), Some(Color::BLACK));
        }
        let through = target.is_some();
        let target = target.or(surface);
        self.stats = PlayfieldStats::default();
        // The playfield's sprites in parts, with the slider bodies between them.
        if let Ok(uploaded) = r.renderer.upload(device, &self.batch, &projection, texture) {
            let mut from = 0;
            for body in self.bodies.as_slice() {
                if let Ok(stats) = r.renderer.draw_range(
                    device,
                    &uploaded,
                    &self.batch,
                    from..body.before_sprite,
                    texture,
                ) {
                    self.stats.sprites += stats;
                }
                from = body.before_sprite;
                let Some(Some(buffer)) = r.slider_buffers.get(body.index as usize) else {
                    continue;
                };
                let origin = layout.to_window(body.position);
                let path = projection
                    .transformed(&layer.then_after(&body.transform))
                    .scaled(layout.scale(), [origin.x, origin.y]);
                let tint = tint_srgb(body.tint, layer_tint);
                self.stats.slider_bodies += 1;
                if r.sliders
                    .draw(
                        device,
                        buffer,
                        &SliderDraw {
                            projection: &path,
                            radius: body.radius,
                            range: body.range,
                            tint,
                            gradient: self.view.sliders.visuals.gradient(body.gradient),
                        },
                        target,
                    )
                    .is_err()
                {
                    // A failed prepass may have left its target bound.
                    device.begin_pass(target, None);
                }
            }
            // The playfield, the bubbles over it, then the HUD.
            let bubbles_at = self.bubbles_at.max(from);
            for range in [from..bubbles_at, bubbles_at..u32::MAX] {
                if range.start == bubbles_at && !self.bubble_shapes.is_empty() {
                    let _ =
                        r.shape_renderer
                            .draw(device, &self.bubble_shapes, &projection, texture);
                }
                if let Ok(stats) =
                    r.renderer
                        .draw_range(device, &uploaded, &self.batch, range, texture)
                {
                    self.stats.sprites += stats;
                }
            }
        }
        if !self.hud_shapes.is_empty() {
            let _ = r
                .shape_renderer
                .draw(device, &self.hud_shapes, &projection, texture);
        }
        let _ = r
            .text_renderer
            .draw(device, &self.text, &projection, texture);
        if !self.cover_shapes.is_empty() {
            let _ = r
                .shape_renderer
                .draw(device, &self.cover_shapes, &projection, texture);
        }
        // Without the pause or fail menu the cursor is over the break's line and the practice
        // bar: the player points at the bar with it.
        let over_play = paused <= 0.0;
        if over_play && !self.menu_shapes.is_empty() {
            let _ = r
                .shape_renderer
                .draw(device, &self.menu_shapes, &projection, texture);
            let _ = r
                .text_renderer
                .draw(device, &self.menu_text, &projection, texture);
        }
        let _ = r.renderer.draw(device, &self.cursor, &projection, texture);
        if !self.cursor_shapes.is_empty() {
            let _ = r
                .shape_renderer
                .draw(device, &self.cursor_shapes, &projection, texture);
        }
        if through && let Some(backdrop) = &mut r.pause_backdrop {
            backdrop.composite(device, surface, radius, amount, self.gamma);
        }
        if !over_play && !self.menu_shapes.is_empty() {
            let _ = r
                .shape_renderer
                .draw(device, &self.menu_shapes, &projection, texture);
            let _ = r
                .text_renderer
                .draw(device, &self.menu_text, &projection, texture);
        }
    }

    /// Draws `snapshot`, a miss preview's (ADR-0249), into `target` of `size` pixels over
    /// `clear`: the playfield's objects with the cursor, its trail and its ripples, the
    /// playfield at `origin` with `scale` pixels per osu!pixel. Without the background,
    /// the HUD and the menus; targets the surface again after. Does not allocate once the
    /// batches have room.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_preview<D: Device>(
        &mut self,
        r: &mut SceneGpu<D>,
        device: &mut D,
        target: &D::RenderTarget,
        size: Extent,
        origin: [f32; 2],
        scale: f32,
        now_ns: u64,
        snapshot: &PlaySnapshot,
        clear: Color,
    ) {
        self.uploads.process(device, &mut r.textures);
        self.glyphs.process(device, &mut r.textures);
        self.resolve_textures();
        let textures = &*self.resolved;
        let (width, height) = (size.width as f32, size.height as f32);
        let layout = PlayfieldLayout::at(Vec2::new(origin[0], origin[1]), scale, [width, height]);
        self.batch.clear();
        self.cursor.clear();
        self.cursor_shapes.clear();
        self.view.push(
            &mut self.batch,
            &mut self.bodies,
            &layout,
            snapshot,
            now_ns,
            textures,
        );
        self.view
            .push_cursor(&mut self.cursor, &layout, snapshot, now_ns, None, textures);
        self.view
            .push_ripple_rings(&mut self.cursor_shapes, &layout, snapshot, now_ns, textures);
        if self.cursor_style == CursorStyle::Slam {
            self.view.push_slam_cursors(
                &mut self.cursor_shapes,
                &self.cursor_theme,
                textures.white,
                self.view.cursor_tint(snapshot, now_ns),
            );
        }
        device.begin_pass(Some(target), Some(clear));
        r.renderer.begin_frame();
        r.shape_renderer.begin_frame();
        let gpu_textures = &r.textures;
        let projection = Projection::pixels(size);
        let texture = |id| gpu_textures.get(id);
        let _ = r.sliders.begin_frame(device, size);
        if let Ok(uploaded) = r.renderer.upload(device, &self.batch, &projection, texture) {
            let mut from = 0;
            for body in self.bodies.as_slice() {
                let _ = r.renderer.draw_range(
                    device,
                    &uploaded,
                    &self.batch,
                    from..body.before_sprite,
                    texture,
                );
                from = body.before_sprite;
                let Some(Some(buffer)) = r.slider_buffers.get(body.index as usize) else {
                    continue;
                };
                let origin = layout.to_window(body.position);
                let path = projection
                    .transformed(&body.transform)
                    .scaled(layout.scale(), [origin.x, origin.y]);
                if r.sliders
                    .draw(
                        device,
                        buffer,
                        &SliderDraw {
                            projection: &path,
                            radius: body.radius,
                            range: body.range,
                            tint: tint_srgb(body.tint, [1.0; 4]),
                            gradient: self.view.sliders.visuals.gradient(body.gradient),
                        },
                        Some(target),
                    )
                    .is_err()
                {
                    // A failed prepass may have left its target bound.
                    device.begin_pass(Some(target), None);
                }
            }
            let _ = r
                .renderer
                .draw_range(device, &uploaded, &self.batch, from..u32::MAX, texture);
        }
        let _ = r.renderer.draw(device, &self.cursor, &projection, texture);
        if !self.cursor_shapes.is_empty() {
            let _ = r
                .shape_renderer
                .draw(device, &self.cursor_shapes, &projection, texture);
        }
        device.begin_pass(None, None);
    }

    /// The display sizes of the skin's stable pause buttons, if it has them all: stable's
    /// pause menu needs them (ADR-0122).
    pub fn stable_pause_sizes(&self) -> Option<[[f32; 2]; 3]> {
        self.textures.stable_pause_sizes()
    }

    /// Where the active layout puts the pause and fail menus' parts, for
    /// [`slam_play::session::PlaySession::set_menu_placement`] (ADR-0199).
    pub fn menu_placement(&self) -> slam_play::menu_overlay::MenuPlacement {
        self.menu_placement
    }

    /// Which service elements the play shows, for
    /// [`slam_play::session::PlaySession::set_service_options`] (ADR-0142).
    pub fn service_options(&self) -> slam_play::service::ServiceOptions {
        self.service
    }

    /// How the skip button looks with this skin (ADR-0160): the skin's style without its
    /// `play-skip` is lazer's.
    pub fn skip_style(&self) -> slam_play::skip::SkipStyle {
        use slam_play::skip::SkipStyle;
        match (self.skip_style, self.skip_button().1) {
            (SkipStyle::Skin, None) => SkipStyle::Lazer,
            (style, _) => style,
        }
    }

    /// The skip button's layout element (with the game scale) and `play-skip` frame size,
    /// for [`slam_play::session::PlaySession::set_skip_button`] (ADR-0141).
    pub fn skip_button(&self) -> (Option<&LayoutElement>, Option<[f32; 2]>) {
        let size = match &self.own_sprites {
            Some(own) => own.sprites.skip_size(),
            None => self.textures.skip_size(),
        };
        (self.skip_element.as_ref(), size)
    }

    /// Uploads what has been decoded and asks for the HUD's and menu's glyphs, without
    /// drawing: a new look loads behind the play's old one until it is complete
    /// ([`PlayScene::loaded`], ADR-0202). Allocates only as uploads and glyphs come in.
    pub fn load<D: Device>(&mut self, r: &mut SceneGpu<D>, device: &mut D) {
        self.uploads.process(device, &mut r.textures);
        if let Some(own) = &mut self.own_sprites {
            own.uploads.process(device, &mut r.textures);
        }
        self.hud.request_glyphs(&mut self.glyphs);
        self.menu.request_glyphs(&mut self.glyphs);
        let window = device.begin_pass(None, None);
        self.break_countdown.request_glyphs(
            &mut self.glyphs,
            window.width as f32,
            window.height as f32,
        );
        self.glyphs.process(device, &mut r.textures);
    }

    /// Whether every image of the play is uploaded (or failed) and every glyph drawn so far
    /// is ready: the next frame draws everything the scene has. For screenshots; walks the
    /// handles and glyphs.
    pub fn loaded(&self) -> bool {
        self.requests.all_finished(&self.uploads)
            && self
                .own_sprites
                .as_ref()
                .is_none_or(|own| own.requests.all_finished(&own.uploads))
            && self.glyphs.all_ready()
    }

    /// What the last [`PlayScene::draw`] drew of the playfield batch.
    pub fn stats(&self) -> PlayfieldStats {
        self.stats
    }
}

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Rulesets/UI/PlayfieldBorder.cs (corner_length, corner_thickness, updateStyle)
// Ported from osu!lazer 2026.1005.0-lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs (borderContainer's padding)
/// Writes the border `style` of the playfield: white lines two lazer pixels thick, as far out
/// as a circle of `radius` osu!pixels at the playfield's edge reaches. At corners each runs a
/// twentieth of its side.
fn push_border(
    batch: &mut SpriteBatch,
    white: slam_render::atlas::AtlasRegion,
    layout: &PlayfieldLayout,
    style: crate::settings::PlayfieldBorder,
    radius: f32,
) {
    use crate::settings::PlayfieldBorder;
    let share = match style {
        PlayfieldBorder::None => return,
        PlayfieldBorder::Corners => 0.05,
        PlayfieldBorder::Full => 0.5,
    };
    let from = layout.to_window(Vec2::new(-radius, -radius));
    let to = layout.to_window(Vec2::new(512.0 + radius, 384.0 + radius));
    let (w, h) = (to.x - from.x, to.y - from.y);
    let [_, window] = layout.window_size();
    let thick = (2.0 * window / 768.0).max(1.0);
    let mut line = |x: f32, y: f32, width: f32, height: f32| {
        batch.push(&Sprite::new(
            white.texture,
            white.uv,
            [x, y],
            [width, height],
        ));
    };
    for y in [from.y, to.y - thick] {
        line(from.x, y, w * share, thick);
        line(to.x - w * share, y, w * share, thick);
    }
    for x in [from.x, to.x - thick] {
        line(x, from.y, thick, h * share);
        line(x, to.y - h * share, thick, h * share);
    }
}

impl<D: Device> SceneGpu<D> {
    /// Destroys the play's GPU resources. Navigation: frees.
    pub fn destroy(self, device: &mut D) {
        let Self {
            mut textures,
            renderer,
            text_renderer,
            shape_renderer,
            mut sliders,
            slider_buffers,
            pause_backdrop,
        } = self;
        if let Some(backdrop) = pause_backdrop {
            backdrop.destroy(device);
        }
        for buffer in slider_buffers.into_iter().flatten() {
            sliders.release(device, buffer);
        }
        sliders.destroy(device);
        renderer.destroy(device);
        text_renderer.destroy(device);
        shape_renderer.destroy(device);
        for texture in textures.drain() {
            device.destroy_texture(texture);
        }
    }
}

/// The skin's sounds of the countdown and the section pass or fail (ADR-0140).
fn service_samples(
    skins: SampleSkins<'_>,
    cache: &mut SampleCache,
) -> slam_play::gameplay_sounds::ServiceSamples {
    let effect =
        |name: &str, cache: &mut SampleCache| slam_play::hitsounds::effect(name, skins, cache);
    let mut samples = slam_play::gameplay_sounds::ServiceSamples::default();
    for (slot, name) in samples
        .countdown
        .iter_mut()
        .zip(slam_play::service::COUNTDOWN_SAMPLES)
    {
        *slot = effect(name, cache);
    }
    samples.section_pass = effect("sectionpass", cache);
    samples.section_fail = effect("sectionfail", cache);
    samples
}

#[cfg(test)]
mod tests {
    use super::*;
    use slam_ui::hud_layout::Anchor;

    fn element(kind: ComponentKind, sprite: Option<&str>) -> LayoutElement {
        LayoutElement {
            sprite: sprite.map(str::to_owned),
            ..LayoutElement::new(kind, Anchor::TopLeft, [0.0, 0.0])
        }
    }

    #[test]
    fn the_hud_and_preview_get_the_current_counter_labels() {
        let loc = Localizer::builtin().unwrap();
        loc.set_language("zh-CN").unwrap();
        let labels = hud_labels(&loc);
        assert_eq!(labels.guest, "游客");
        assert_eq!(labels.info.judgements, ["优", "良", "可", "失误"]);
        assert_eq!(labels.info.clicks, ["次", "/秒"]);
        assert_eq!(labels.info.longest_combo, ["最长", "连击"]);
        assert_eq!(labels.info.score, "得分");
        assert_eq!(labels.info.accuracy, "准确率");
        assert_eq!(labels.info.combo, "连击");
        loc.set_language("en").unwrap();
        assert_eq!(hud_labels(&loc).info.score, "SCORE");
        // As lazer writes it on the box, not as the editor lists the element.
        assert_eq!(hud_labels(&loc).info.black_box, "Big Black Box");
    }

    #[test]
    fn the_table_of_scores_takes_those_of_the_profile() {
        let dir = std::env::temp_dir().join(format!("slam-board-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hash = "0123456789abcdef0123456789abcdef";
        let record = |score: i64, rules: &str| {
            serde_json::json!({
                "date": 1, "total_score": score, "accuracy": 0.5, "max_combo": 7, "rank": "A",
                "mods": [], "statistics": {}, "player": "p", "replay": null, "rules": rules,
            })
        };
        let lazer = slam_osu::RulesProfile::Lazer.name();
        let stable = slam_osu::RulesProfile::Stable.name();
        let mut scores = [record(10, lazer), record(30, stable), record(20, lazer)];
        scores[0]["player"] = crate::replays::PLAYER_NAME.into();
        let file = serde_json::json!({"version": crate::scores::VERSION, "scores": scores});
        std::fs::write(dir.join(format!("{hash}.json")), file.to_string()).unwrap();
        let mut settings = PlaySettings::default();
        assert!(board_scores(&settings, hash, "游客").is_empty());
        settings.scores = Some(dir.clone());
        settings.scores_profile = slam_osu::RulesProfile::Lazer;
        let found = board_scores(&settings, hash, "游客");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found[1].player, "游客");
        assert_eq!(found.iter().map(|s| s.score).collect::<Vec<_>>(), [20, 10]);
        assert_eq!(
            (
                found[0].player.as_str(),
                found[0].accuracy,
                found[0].max_combo
            ),
            ("p", 0.5, 7)
        );
    }

    #[test]
    fn another_hud_brings_its_own_textures_at_the_same_revision() {
        use slam_render::fake_device::{Fake, LIMITS};
        let root = std::env::temp_dir().join(format!("slam-hud-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (folder, width) in [("a", 10), ("b", 20)] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            crate::screenshot::Frame {
                width,
                height: 10,
                pixels: vec![255; width as usize * 40],
            }
            .write_png(&root.join(folder).join("score-0.png"))
            .unwrap();
        }
        let map =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../slam-osu/tests/data/slider-samples.osu");
        let labels = hud_labels(&Localizer::builtin().unwrap());
        let (prepared, maker) = prepare_with_huds(
            &map,
            &PlaySettings::default(),
            LIMITS,
            Arc::new(FontRegistry::with_builtin()),
            &labels,
            false,
        )
        .unwrap();
        let mut scene = prepared.scene;
        let mut device = Fake::default();
        let mut gpu = scene.start(&mut device, Duration::ZERO, None);
        let mut huds = ["a", "b"].map(|folder| {
            let layout = [element(ComponentKind::Score, Some(folder))];
            maker.part(&layout, Some(&root), &labels)
        });
        let deadline = Instant::now() + Duration::from_secs(30);
        for hud in &mut huds {
            while !scene.warm_hud(hud, &mut gpu, &mut device) {
                assert!(Instant::now() < deadline, "the images do not come in");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let revision = |hud: &HudPart| hud.sprites.as_ref().unwrap().uploads.revision();
        assert_eq!(revision(&huds[0]), revision(&huds[1]));
        let snapshot = PlaySnapshot::default();
        let mut digit_width = |hud: &mut HudPart| {
            scene.swap_hud(hud);
            // Nothing new comes in between the two: only the swap tells them apart.
            scene.lay_out_hud(&mut gpu, &mut device, Extent::new(640, 360), 0, &snapshot);
            let digit = scene.resolved.hud.score.digits[0].map(|digit| digit.size.x);
            scene.swap_hud(hud);
            digit
        };
        let [a, b] = &mut huds;
        assert_eq!(digit_width(a), Some(10.0));
        assert_eq!(digit_width(b), Some(20.0));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hud_layers_load_the_first_folder_of_each_kind() {
        let root = std::env::temp_dir().join(format!("slam-hud-layers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("digits")).unwrap();
        std::fs::write(root.join("digits/score-0.png"), b"x").unwrap();
        let check = slam_skin::ImageCheck::new(|_| true);
        let layout = [
            element(ComponentKind::Score, Some("digits")),
            // Only the first folder of a kind is used.
            element(ComponentKind::Score, Some("gone")),
            // A missing folder: elements of its kind draw from the skin, even when a later
            // one names a folder that exists.
            element(ComponentKind::Combo, Some("gone")),
            element(ComponentKind::Combo, Some("digits")),
            // A kind without skin textures takes none.
            element(ComponentKind::UnstableRate, Some("digits")),
            element(ComponentKind::Accuracy, None),
        ];
        let layers = hud_layers(&layout, Some(&root), check.clone());
        assert!(layers.has(&ComponentKind::Score));
        assert!(!layers.has(&ComponentKind::Combo));
        assert!(!layers.has(&ComponentKind::UnstableRate));
        assert!(!layers.has(&ComponentKind::Accuracy));
        // A built-in layout has no folder to look in.
        assert!(!hud_layers(&layout, None, check).has(&ComponentKind::Score));
        let _ = std::fs::remove_dir_all(&root);
    }
}
