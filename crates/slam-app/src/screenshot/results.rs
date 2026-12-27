//! Screenshots of the results screen B and its miss browser (ADR-0248) with a synthetic play,
//! a viewing aid for comparing them with `docs/design/mockups/results-b.png`,
//! `results-misses.png` and `storyboard-results.png`. The screen is drawn by its view as the
//! shell draws it, over a stand-in for the beatmap's background. There are no references:
//! the frames are looked at, not compared.

use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_render::upload::{
    TextureKind, TextureLoaderConfig, TextureRequests, TextureState, TextureUploads, texture_loader,
};
use slam_render::{Color, Device, Extent};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::i18n::Localizer;
use slam_ui::results::board::{LocalScore, Performance, ResultsDetail, ResultsHeader};
use slam_ui::results::misses::{CursorPoint, FrameObject, MissBrowser, MissEntry, MissKind};
use slam_ui::results::{
    Rank, Results, ResultsData, ResultsExtra, ResultsMods, ResultsSnapshot, ResultsStat,
    ResultsView, StatKind,
};
use slam_ui::screen::{Pose, Stage};
use slam_ui::theme::Theme;

use super::Frame;
use super::REFERENCE_RENDERER;
use super::intro::{
    Gl, Gpu, draw_clipped_layers, draw_clipped_layers_with, settle, with_headless_gl,
};
use super::loader::backdrop_image;
use crate::settings::Settings;
use crate::shell::Rows;
use crate::shell::language::interface_views;

/// One frame's variation of the screen.
struct Variant {
    name: &'static str,
    language: &'static str,
    /// The miss browser open on this miss.
    browser: Option<usize>,
    /// The record has no analysis (saved before ADR-0247).
    old: bool,
    /// Into the entrance, ms; `None` at rest.
    entrance_ms: Option<u64>,
    /// Another rank than the sample's.
    rank: Option<Rank>,
    /// The note under the dimmed replay button.
    notice: bool,
    /// The browser's preview drawn by the gameplay renderer from an Autoplay of a test
    /// beatmap (ADR-0249), at this many ms from its miss; `None`: the saved cursor plays.
    preview: Option<f64>,
    /// The preview zoomed this much onto the miss.
    zoom: f32,
}

const fn variant(name: &'static str, language: &'static str) -> Variant {
    Variant {
        name,
        language,
        browser: None,
        old: false,
        entrance_ms: None,
        rank: None,
        notice: false,
        preview: None,
        zoom: 1.0,
    }
}

const VARIANTS: [Variant; 15] = [
    variant("results", "en"),
    variant("results-ru", "ru"),
    Variant {
        old: true,
        ..variant("results-old", "ru")
    },
    Variant {
        entrance_ms: Some(900),
        ..variant("results-entrance", "en")
    },
    Variant {
        notice: true,
        ..variant("results-notice", "ru")
    },
    Variant {
        browser: Some(2),
        ..variant("misses", "en")
    },
    Variant {
        browser: Some(0),
        ..variant("misses-ru", "ru")
    },
    Variant {
        browser: Some(2),
        preview: Some(-180.0),
        ..variant("misses-preview", "ru")
    },
    Variant {
        browser: Some(2),
        preview: Some(-180.0),
        zoom: 2.5,
        ..variant("misses-zoom", "en")
    },
    Variant {
        entrance_ms: Some(1580),
        rank: Some(Rank::S),
        ..variant("rank-s-1-fall", "ru")
    },
    Variant {
        entrance_ms: Some(1690),
        rank: Some(Rank::S),
        ..variant("rank-s-2-blow", "ru")
    },
    Variant {
        entrance_ms: Some(1800),
        rank: Some(Rank::S),
        ..variant("rank-s-3-wave", "ru")
    },
    Variant {
        entrance_ms: Some(2510),
        rank: Some(Rank::S),
        ..variant("rank-s-4-shine", "ru")
    },
    Variant {
        entrance_ms: Some(4000),
        rank: Some(Rank::X),
        ..variant("rank-x-rest", "ru")
    },
    Variant {
        entrance_ms: Some(1690),
        rank: Some(Rank::D),
        ..variant("rank-d-blow", "ru")
    },
];

/// The results screen B in its variants, each a frame `size` big: on Mesa's llvmpipe unless
/// `any_renderer`.
pub fn render_results(
    size: (u32, u32),
    any_renderer: bool,
) -> Result<Vec<(String, Frame)>, String> {
    let extent = Extent::new(size.0, size.1);
    with_headless_gl(size, move |device| {
        let driver = device.driver_info();
        if !any_renderer && !driver.contains(REFERENCE_RENDERER) {
            return Err(format!(
                "the references are drawn on {REFERENCE_RENDERER}, not {driver}"
            ));
        }
        let mut gpu = Gpu::new(device)?;
        let mut frames = Vec::new();
        for variant in VARIANTS.iter().filter(|v| super::settings::wanted(v.name)) {
            match shoot(device, &mut gpu, extent, variant) {
                Ok(frame) => frames.push((variant.name.to_owned(), frame)),
                Err(e) => {
                    gpu.destroy(device);
                    return Err(format!("{}: {e}", variant.name));
                }
            }
        }
        gpu.destroy(device);
        Ok(frames)
    })
}

/// A small, deterministic pseudo-random number in 0..1.
fn noise(i: u32) -> f64 {
    let x = (f64::from(i) * 12.9898).sin() * 43_758.545;
    x - x.floor()
}

/// The play the results layouts' pictures show (ADR-0301).
pub fn sample() -> slam_ui::results::picture::Sample {
    slam_ui::results::picture::Sample {
        data: data("en"),
        detail: detail(false),
    }
}

fn data(language: &str) -> ResultsData {
    let mut stats = [ResultsStat::default(); StatKind::COUNT];
    for (kind, value) in [
        (StatKind::Great, 252),
        (StatKind::Ok, 18),
        (StatKind::Meh, 3),
        (StatKind::Miss, 7),
    ] {
        stats[kind.index()] = ResultsStat { value, maximum: 0 };
    }
    let mods = ResultsMods::new(["HD", "HR"]);
    let columns = crate::shell::mod_columns(slam_osu::RulesProfile::Lazer);
    let mut mod_kinds = [u8::MAX; slam_ui::results::MAX_MODS];
    for (kind, acronym) in mod_kinds.iter_mut().zip(mods.iter()) {
        if let Some(column) = columns.iter().position(|c| c.contains(&acronym.as_str())) {
            *kind = column as u8;
        }
    }
    let _ = language;
    ResultsData {
        id: 1,
        title: "Akina - Cat Loving [Normal]".to_owned(),
        score: 748_310,
        accuracy: 0.9232,
        rank: Rank::A,
        stats,
        combo: 210,
        max_combo: 455,
        mods,
        average_hit_error: Some(4.2),
        average_hit_error_text: None,
        unstable_rate: Some(128.9),
        extra: ResultsExtra::default(),
        header: ResultsHeader {
            title: "Cat Loving".to_owned(),
            artist: "Akina".to_owned(),
            version: "Normal".to_owned(),
            mapper: "Amia".to_owned(),
            player: "sheynor43".to_owned(),
            date: "2026-12-06 13:40".to_owned(),
            stars: Some(2.42),
            mod_kinds,
        },
    }
}

fn detail(old: bool) -> ResultsDetail {
    let local = [
        (Rank::S, 861_958, 0.9514, false),
        (Rank::A, 748_310, 0.9232, true),
        (Rank::A, 702_114, 0.9280, false),
        (Rank::B, 512_400, 0.8811, false),
        (Rank::C, 301_000, 0.7702, false),
    ]
    .map(|(rank, score, accuracy, current)| LocalScore {
        rank,
        score,
        accuracy,
        mods: if current || score > 800_000 {
            "HD HR"
        } else {
            "HD"
        }
        .to_owned(),
        current,
    })
    .to_vec();
    if old {
        return ResultsDetail {
            missing: true,
            local,
            personal_best: Some((861_958, Rank::S)),
            ..ResultsDetail::default()
        };
    }
    let playable = [2_000.0, 112_000.0];
    let timings: Vec<_> = (0..273)
        .map(|i| {
            let t = playable[0] + f64::from(i) * 400.0;
            // About normal around +4 ms, later between 0:50 and 1:10.
            let spread = (noise(i) + noise(i + 1000) + noise(i + 2000) - 1.5) * 50.0;
            let drift = if (52_000.0..72_000.0).contains(&t) {
                9.0
            } else {
                0.0
            };
            [t, 4.0 + spread + drift]
        })
        .collect();
    let health: Vec<f32> = (0..256)
        .map(|i| {
            let x = i as f32 / 255.0;
            (0.85 - 0.25 * x + 0.12 * (x * 31.0).sin() * (x * 7.0).cos()).clamp(0.3, 1.0)
        })
        .collect();
    let trail = |target: f64, from: [f32; 2], to: [f32; 2], press: Option<f64>| {
        (0..72)
            .map(|k| {
                let time = target - 400.0 + f64::from(k) * (800.0 / 72.0);
                let u = (k as f32 / 50.0).min(1.0);
                let pressed = press.is_some_and(|p| (time - (target + p)).abs() < 5.0);
                CursorPoint {
                    time: if pressed {
                        target + press.unwrap_or(0.0)
                    } else {
                        time
                    },
                    position: [
                        from[0] + (to[0] - from[0]) * u,
                        from[1] + (to[1] - from[1]) * u,
                    ],
                    held: pressed,
                    pressed,
                }
            })
            .collect::<Vec<_>>()
    };
    let neighbours = |target: f64, at: [f32; 2]| {
        vec![
            FrameObject {
                time: target - 300.0,
                position: [at[0] - 110.0, at[1] + 40.0],
                radius: 32.0,
                number: 2,
                spinner: false,
            },
            FrameObject {
                time: target,
                position: at,
                radius: 32.0,
                number: 3,
                spinner: false,
            },
            FrameObject {
                time: target + 300.0,
                position: [at[0] + 130.0, at[1] - 40.0],
                radius: 32.0,
                number: 4,
                spinner: false,
            },
        ]
    };
    let miss = |kind, target: f64, offset: Option<f64>, press: Option<f64>, end: [f32; 2]| {
        let at = [256.0, 192.0];
        MissEntry {
            kind,
            object: (target / 400.0) as u32,
            target_ms: target,
            judgement_ms: target + offset.unwrap_or(137.0),
            position: at,
            radius: 32.0,
            offset,
            trajectory: trail(target, [at[0] - 110.0, at[1] + 40.0], end, press),
            neighbours: neighbours(target, at),
        }
    };
    let misses = vec![
        miss(
            MissKind::Circle,
            12_408.0,
            Some(137.0),
            None,
            [200.0, 205.0],
        ),
        miss(
            MissKind::Circle,
            31_877.0,
            Some(-151.0),
            Some(-151.0),
            [262.0, 190.0],
        ),
        miss(
            MissKind::Circle,
            42_315.0,
            Some(137.0),
            Some(18.0),
            [306.0, 196.0],
        ),
        miss(MissKind::SliderTick, 58_090.0, None, None, [330.0, 220.0]),
        miss(
            MissKind::Circle,
            67_512.0,
            Some(137.0),
            Some(164.0),
            [270.0, 190.0],
        ),
        miss(
            MissKind::Circle,
            82_946.0,
            Some(137.0),
            None,
            [150.0, 230.0],
        ),
        miss(MissKind::SliderEnd, 101_203.0, None, None, [320.0, 160.0]),
    ];
    ResultsDetail {
        hit_windows: [42.0, 90.0, 137.0],
        timings,
        playable,
        average_error: Some(4.2),
        unstable_rate: Some(128.9),
        health,
        miss_progress: misses
            .iter()
            .map(|m| ((m.target_ms - playable[0]) / (playable[1] - playable[0]) * 100.0) as u8)
            .collect(),
        slider_break_progress: vec![20, 51, 77],
        combo_breaks: 7,
        slider_breaks: 1,
        slider_ends_missed: 1,
        keys: [142, 131],
        aim_error: Some(0.21),
        spinner_rpm: None,
        performance: Some(Performance {
            total: 19.0,
            aim: 9.8,
            speed: 5.1,
            accuracy: 3.6,
            full_combo: 27.0,
        }),
        misses,
        miss_count: 7,
        local,
        personal_best: Some((861_958, Rank::S)),
        replay_saved: true,
        missing: false,
    }
}

/// The miss preview of a shot: its scene, the picture and the snapshot drawn into it.
struct ShotPreview {
    scene: crate::play::scene::PlayScene,
    gpu: crate::play::scene::SceneGpu<Gl>,
    target: <Gl as Device>::RenderTarget,
    extent: Extent,
    snapshot: Box<slam_play::PlaySnapshot>,
    now_ns: u64,
    zoom: slam_ui::results::preview::Zoom,
}

/// The preview of `variant` at `at` ms from its miss: an Autoplay of a test beatmap from
/// the loader's preparation, played to its second object by the preview's capture. Moves the
/// shown miss of `detail` onto that object.
fn shot_preview(
    device: &mut Gl,
    size: Extent,
    theme: &Theme,
    selected: usize,
    at: f64,
    detail: &mut ResultsDetail,
) -> Result<(ShotPreview, [f64; 2]), String> {
    let map = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../slam-osu/tests/data/slider-samples.osu");
    let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
    let settings = crate::play::scene::PlaySettings {
        mods: crate::miss_preview::mods_of(None, &["AT".to_owned()])?,
        ..crate::play::scene::PlaySettings::default()
    };
    let prepared = crate::play::scene::prepare(
        &map,
        &settings,
        device.limits(),
        Arc::new(FontRegistry::with_builtin()),
        &crate::play::scene::hud_labels(&localizer),
    )?;
    let object = &prepared.beatmap.hit_objects[1];
    let miss_ms = object.start_time;
    let position = object.stacked_position();
    if let Some(miss) = detail.misses.get_mut(selected) {
        miss.target_ms = miss_ms;
        miss.position = [position.x, position.y];
        miss.radius = object.defaults.radius() as f32;
    }
    let frames = crate::miss_preview::capture(
        &prepared.beatmap,
        &prepared.mods,
        slam_osu::RulesProfile::Lazer,
        prepared.sounds,
        None,
        None,
        miss_ms,
        1,
        &std::sync::atomic::AtomicU64::new(1),
    );
    let mut scene = prepared.scene;
    let mut gpu = scene.start(device, Duration::from_secs(2), None);
    let deadline = Instant::now() + super::LOAD_TIMEOUT;
    while !scene.loaded() {
        scene.load(&mut gpu, device);
        if Instant::now() > deadline {
            return Err("the preview's images did not load".to_owned());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let field =
        slam_ui::results::misses::BrowserLayout::new(size.width as f32, size.height as f32, theme)
            .field;
    let extent = Extent::new(field.width.round() as u32, field.height.round() as u32);
    let target = device
        .create_render_target(&slam_render::RenderTargetDesc {
            size: extent,
            format: slam_render::TextureFormat::Rgba8,
        })
        .map_err(|e| e.to_string())?;
    let mut snapshot = Box::<slam_play::PlaySnapshot>::default();
    let now_ns = frames
        .write(at, &mut snapshot)
        .ok_or("the preview kept nothing")?;
    let span = frames.span();
    Ok((
        ShotPreview {
            scene,
            gpu,
            target,
            extent,
            snapshot,
            now_ns,
            zoom: slam_ui::results::preview::Zoom::default(),
        },
        span,
    ))
}

struct State {
    glyphs: GlyphCache,
    view: ResultsView,
    snapshot: ResultsSnapshot,
    uploads: TextureUploads,
    backdrop: slam_render::upload::TextureHandle,
    _requests: TextureRequests,
    shapes: ShapeBatch,
    text: SpriteBatch,
    dim: f32,
    now_ns: u64,
    preview: Option<ShotPreview>,
}

fn shoot(device: &mut Gl, gpu: &mut Gpu, size: Extent, variant: &Variant) -> Result<Frame, String> {
    let settings = Settings::default();
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
    localizer
        .set_language(variant.language)
        .map_err(|e| e.to_string())?;
    let rows = Rows::new(&settings);
    let views = interface_views(&registry, theme, &localizer, &rows, &settings);
    let mut detail = detail(variant.old);
    let mut preview = None;
    let mut source = None;
    let mut zoom = slam_ui::results::preview::Zoom::default();
    if let (Some(selected), Some(at)) = (variant.browser, variant.preview) {
        let (shot, span) = shot_preview(device, size, &theme, selected, at, &mut detail)?;
        let mut shot = shot;
        if variant.zoom > 1.0 {
            zoom.zoom = variant.zoom;
            zoom.centre_on(detail.misses[selected].position);
            shot.zoom = zoom;
        }
        preview = Some(shot);
        source = Some((span, at));
    }
    let mut data = data(variant.language);
    if let Some(rank) = variant.rank {
        data.rank = rank;
        data.accuracy = match rank {
            Rank::X => 1.0,
            Rank::S => 0.9720,
            _ => 0.62,
        };
    }
    let mut snapshot = Results::new(data)
        .snapshot()
        .settled(Some(Arc::new(detail)));
    let mut now_ns = 10_000_000_000;
    if let Some(ms) = variant.entrance_ms {
        snapshot.skipped = false;
        snapshot.since_ns = Some(0);
        now_ns = ms * 1_000_000;
    }
    if let Some(selected) = variant.browser {
        let mut browser = MissBrowser::open(selected, 0);
        match source {
            Some((span, at)) => {
                browser.set_source(
                    slam_ui::results::preview::PreviewSource::Ready { id: 1, span },
                    0,
                );
                browser.playback.playing = false;
                browser.playback.anchor_ms = at;
                browser.zoom = zoom;
            }
            None => {
                // The saved cursor plays, stopped a little before the target.
                let miss = &snapshot.detail.as_ref().map(|d| d.misses[selected].clone());
                if let Some(miss) = miss {
                    let span = [
                        miss.trajectory
                            .first()
                            .map_or(0.0, |p| p.time - miss.target_ms),
                        miss.trajectory
                            .last()
                            .map_or(0.0, |p| p.time - miss.target_ms),
                    ];
                    browser
                        .set_source(slam_ui::results::preview::PreviewSource::Cursor { span }, 0);
                    browser.playback.playing = false;
                    browser.playback.anchor_ms = -60.0;
                }
            }
        }
        snapshot.browser = Some(browser);
    }
    if variant.notice {
        snapshot.notice_since = Some(now_ns - 500_000_000);
    }
    let config = TextureLoaderConfig {
        max_textures: 8,
        ..TextureLoaderConfig::new(device.limits())
    };
    let (mut requests, uploads) = texture_loader(&config).map_err(|e| e.to_string())?;
    let backdrop = requests
        .load_pixels(backdrop_image(480, 270), TextureKind::Standalone)
        .map_err(|e| format!("{:?}", e.reason))?;
    let mut state = State {
        glyphs: glyph_atlas(registry, &GlyphAtlasConfig::new(device.limits()))
            .map_err(|e| e.to_string())?,
        view: views.results,
        snapshot,
        uploads,
        backdrop,
        _requests: requests,
        shapes: ShapeBatch::with_capacity(4096),
        text: SpriteBatch::with_capacity(16384),
        dim: 0.6,
        now_ns,
        preview,
    };
    let deadline = Instant::now() + super::LOAD_TIMEOUT;
    while !matches!(state.uploads.get(state.backdrop), TextureState::Ready(_)) {
        state.uploads.process(device, &mut gpu.textures);
        if Instant::now() > deadline {
            return Err("the backdrop did not load".to_owned());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let background = theme.background;
    let frame = settle(
        device,
        gpu,
        &mut state,
        |state| &mut state.glyphs,
        background,
        size,
        |device, gpu, state| state.draw(device, gpu, size),
    );
    if let Some(preview) = state.preview.take() {
        preview.gpu.destroy(device);
        device.destroy_render_target(preview.target);
    }
    frame
}

impl State {
    fn draw(&mut self, device: &mut Gl, gpu: &mut Gpu, size: Extent) -> Result<(), String> {
        let (width, height) = (size.width as f32, size.height as f32);
        if let Some(p) = &mut self.preview {
            let (origin, scale) = p.zoom.fit(p.extent.width as f32, p.extent.height as f32);
            p.scene.draw_preview(
                &mut p.gpu,
                device,
                &p.target,
                p.extent,
                origin,
                scale,
                p.now_ns,
                &p.snapshot,
                Color::rgb(0.047, 0.035, 0.063),
            );
        }
        self.uploads.process(device, &mut gpu.textures);
        self.shapes.clear();
        self.text.clear();
        if let TextureState::Ready(region) = self.uploads.get(self.backdrop) {
            self.shapes.push_shape(&Shape::new(
                region.texture,
                region.uv,
                [0.0, 0.0],
                [width, height],
                Color::WHITE,
            ));
            self.shapes.push_shape(&Shape::new(
                gpu.white.texture,
                gpu.white.uv,
                [0.0, 0.0],
                [width, height],
                Color {
                    a: self.dim,
                    ..Color::rgb(0.0, 0.0, 0.0)
                },
            ));
        }
        let split = self.view.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            width,
            height,
            &self.snapshot,
            Pose {
                opacity: 1.0,
                offset: 0.0,
                scale: 1.0,
                stage: Stage::Rest,
            },
            gpu.white,
            self.now_ns,
        );
        let end = (self.shapes.len(), self.text.len());
        let layer = |(shapes, text): (usize, usize)| crate::panel_layers::PanelLayer {
            shapes_end: shapes as u32,
            text_end: text as u32,
            clip: None,
        };
        let picture = self.preview.as_ref().map(|p| {
            (
                slam_ui::results::misses_view::PREVIEW_TEXTURE,
                device.render_target_texture(&p.target),
            )
        });
        // The miss browser is a layer over the screen's texts.
        match split {
            Some(at) => draw_clipped_layers_with(
                device,
                gpu,
                &self.shapes,
                &self.text,
                size,
                &[layer(at), layer(end)],
                picture.as_slice(),
            ),
            None => draw_clipped_layers(device, gpu, &self.shapes, &self.text, size, &[layer(end)]),
        }
    }
}

#[cfg(test)]
#[path = "results_audit.rs"]
mod audit;
