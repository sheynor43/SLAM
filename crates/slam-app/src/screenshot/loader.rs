//! Screenshots of the screen before play (ADR-0246) with a synthetic beatmap, a viewing aid
//! for comparing it with `docs/design/mockups/loader.png`, `storyboard-play.png` and
//! `storyboard-direct.png`. The screen is drawn by its view directly, as the shell draws it,
//! over a stand-in for the song select's dimmed background, with the logo and its loading
//! arc as the shell holds them over it. There are no references: the frames are looked at,
//! not compared.

use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_render::image::Image;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_render::upload::{
    TextureKind, TextureLoaderConfig, TextureRequests, TextureState, TextureUploads, texture_loader,
};
use slam_render::{Color, Device, Extent};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::i18n::Localizer;
use slam_ui::menu::LogoSnapshot;
use slam_ui::player_loader::{
    CARD_MODS, DEFAULT_COLLAPSED, LoaderCard, PlayerLoader, PlayerLoaderView,
};
use slam_ui::settings_screen::SettingsView;
use slam_ui::song_select::ScoreMods;
use slam_ui::theme::Theme;

use super::Frame;
use super::REFERENCE_RENDERER;
use super::intro::{Gl, Gpu, draw_clipped_layers, settle, with_headless_gl};
use crate::settings::Settings;
use crate::shell::Rows;
use crate::shell::language::interface_views;

/// How long a shot's clock runs, in 50 ms frames: past the card's growth and the column's
/// slide, with the arc a little way round.
const FRAMES: u32 = 30;
const FRAME_NS: u64 = 50_000_000;

/// One frame's variation of the screen.
struct Variant {
    name: &'static str,
    language: &'static str,
    /// Without the card and the column (`gameplay.player_loader` off).
    direct: bool,
    /// The groups folded.
    collapsed: [bool; 4],
    /// The play prepared and the pointer on the quick settings: «Loading paused».
    held: bool,
    hints: bool,
    /// Long title and artist, and many mods.
    long: bool,
    /// A last play of the beatmap to match its offset to.
    matching: bool,
    /// Stable's interface (ADR-0319); `shut`: its bar down to its top.
    stable: bool,
    shut: bool,
}

const fn variant(name: &'static str, language: &'static str) -> Variant {
    Variant {
        name,
        language,
        direct: false,
        collapsed: DEFAULT_COLLAPSED,
        held: false,
        hints: true,
        long: false,
        matching: false,
        stable: false,
        shut: false,
    }
}

const VARIANTS: [Variant; 11] = [
    Variant {
        matching: true,
        ..variant("loader-offset", "en")
    },
    variant("loader", "en"),
    variant("loader-ru", "ru"),
    Variant {
        held: true,
        ..variant("loader-held", "en")
    },
    Variant {
        collapsed: [false, false, false, false],
        ..variant("loader-open", "en")
    },
    Variant {
        collapsed: [true, true, true, true],
        hints: false,
        ..variant("loader-folded", "ru")
    },
    Variant {
        long: true,
        ..variant("loader-long", "ru")
    },
    Variant {
        direct: true,
        ..variant("direct", "en")
    },
    Variant {
        stable: true,
        ..variant("stable", "en")
    },
    Variant {
        stable: true,
        ..variant("stable-ru", "ru")
    },
    Variant {
        stable: true,
        shut: true,
        ..variant("stable-shut", "en")
    },
];

/// The screen before play in its variants, each a frame `size` big: on Mesa's llvmpipe
/// unless `any_renderer`.
pub fn render_loader(size: (u32, u32), any_renderer: bool) -> Result<Vec<(String, Frame)>, String> {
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
        for variant in &VARIANTS {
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

struct State {
    glyphs: GlyphCache,
    view: PlayerLoaderView,
    rows: SettingsView,
    screen: PlayerLoader,
    card: LoaderCard,
    uploads: TextureUploads,
    backdrop: slam_render::upload::TextureHandle,
    _requests: TextureRequests,
    shapes: ShapeBatch,
    text: SpriteBatch,
    theme: Theme,
    dim: f32,
    beat: LogoSnapshot,
    now_ns: u64,
    moved: u32,
}

fn shoot(device: &mut Gl, gpu: &mut Gpu, size: Extent, variant: &Variant) -> Result<Frame, String> {
    let settings = Settings::default();
    let theme = Theme::default().with_hotkey_hints(variant.hints);
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
    localizer
        .set_language(variant.language)
        .map_err(|e| e.to_string())?;
    let rows = Rows::new(&settings);
    let views = interface_views(&registry, theme, &localizer, &rows, &settings);
    let (width, height) = (size.width as f32, size.height as f32);
    let mut screen = if variant.direct {
        PlayerLoader::direct(0.5, 0)
    } else if variant.stable {
        let quick = crate::shell::player_loader::stable_quick_rows(&rows, &settings);
        let mut screen = PlayerLoader::stable(&quick, 0.3, 0);
        if variant.shut {
            // Past its hold with the pointer away: it falls back to its top.
            screen.advance(600 * 1_000_000, &theme);
        }
        screen
    } else {
        let quick = crate::shell::player_loader::quick_rows(&rows, &settings, 0.0);
        PlayerLoader::new(&quick, variant.collapsed, 0)
    };
    if variant.held {
        let layout = screen.layout(width, height, &theme);
        screen.set_prepared(true, 0);
        let [x, y] = layout.column().centre();
        screen.pointer(x, y, &layout);
    }
    let mods: &[&str] = if variant.long {
        &["HD", "HR", "DT", "FL", "SO", "NF"]
    } else {
        &["HD", "HR"]
    };
    let columns = crate::shell::mod_columns(slam_osu::RulesProfile::Lazer);
    let mods = ScoreMods::from_acronyms(mods.iter().copied());
    let mut mod_kinds = [u8::MAX; CARD_MODS];
    for (kind, acronym) in mod_kinds.iter_mut().zip(mods.iter()) {
        if let Some(column) = columns.iter().position(|c| c.contains(&acronym)) {
            *kind = column as u8;
        }
    }
    // The long card's Double Time is at 1.2x: its pill says so.
    let mut mod_details = [slam_ui::song_select::mod_select::TileDetail::None; CARD_MODS];
    if variant.long {
        mod_details[2] = slam_ui::song_select::mod_select::TileDetail::Speed(120);
    }
    let (title, artist) = if variant.long {
        (
            "Gimme! Gimme! Gimme! (A Man After Midnight) (Nightcore Extended Mix)",
            "A*Teens feat. a very long list of guest artists",
        )
    } else {
        ("Cat Loving", "Akina")
    };
    if variant.matching {
        screen.set_suggestion(Some(-4.0));
    }
    let card = LoaderCard {
        key: 1,
        title: Arc::from(title),
        artist: Arc::from(artist),
        version: Arc::from("Normal"),
        stars: Some(2.42),
        stats: [3.4, 5.5, 4.5, 4.0],
        mods,
        mod_kinds,
        mod_details,
        offset: offset_texts(&localizer, variant.matching),
    };
    let config = TextureLoaderConfig {
        max_textures: 8,
        ..TextureLoaderConfig::new(device.limits())
    };
    let (mut requests, uploads) = texture_loader(&config).map_err(|e| e.to_string())?;
    let backdrop = requests
        .load_pixels(backdrop_image(480, 270), TextureKind::Standalone)
        .map_err(|e| format!("{:?}", e.reason))?;
    let mut beat = LogoSnapshot::default();
    for (i, bar) in beat.bars.iter_mut().enumerate() {
        *bar = 0.08 + 0.12 * ((i as f32 * 0.7).sin() * (i as f32 * 0.23).cos()).abs();
    }
    let mut state = State {
        glyphs: glyph_atlas(registry, &GlyphAtlasConfig::new(device.limits()))
            .map_err(|e| e.to_string())?,
        view: views.loader,
        rows: views.settings,
        screen,
        card,
        uploads,
        backdrop,
        _requests: requests,
        shapes: ShapeBatch::with_capacity(512),
        text: SpriteBatch::with_capacity(8192),
        theme,
        dim: settings.song_select.background_dim as f32,
        beat,
        // Stable's bar stands still once it has risen: the clock starts where its loading
        // ring is about to come, so that the frames change until it has.
        now_ns: if variant.stable { 700 * 1_000_000 } else { 0 },
        moved: 0,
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
    settle(
        device,
        gpu,
        &mut state,
        |state| &mut state.glyphs,
        background,
        size,
        |device, gpu, state| state.draw(device, gpu, size),
    )
}

impl State {
    fn draw(&mut self, device: &mut Gl, gpu: &mut Gpu, size: Extent) -> Result<(), String> {
        let (width, height) = (size.width as f32, size.height as f32);
        self.uploads.process(device, &mut gpu.textures);
        if self.moved < FRAMES {
            self.moved += 1;
            self.now_ns += FRAME_NS;
        }
        let now_ns = self.now_ns;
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
        let frame = self.screen.frame();
        self.view.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            &mut self.rows,
            &frame,
            &self.card,
            width,
            height,
            1.0,
            now_ns,
            gpu.white,
        );
        // The logo the shell holds over the screen, and the arc round it.
        let screen_end = (self.shapes.len() as u32, self.text.len() as u32);
        let layout = frame.layout(width, height, &self.theme);
        let place = layout.logo_place();
        if let Some(art) = gpu.logo.as_ref() {
            slam_ui::menu::view::push_logo(
                &mut self.shapes,
                art,
                gpu.white,
                &self.theme,
                &self.beat,
                place.centre,
                place.size,
                place.opacity,
                None,
            );
        }
        slam_ui::choreography::push_loading_arc(
            &mut self.shapes,
            gpu.white,
            place,
            frame.arc_turns(now_ns, &self.theme),
            self.theme.text,
            frame.arc(now_ns, &self.theme),
        );
        let layers = [
            crate::panel_layers::PanelLayer {
                shapes_end: screen_end.0,
                text_end: screen_end.1,
                clip: None,
            },
            crate::panel_layers::PanelLayer {
                shapes_end: self.shapes.len() as u32,
                text_end: self.text.len() as u32,
                clip: None,
            },
        ];
        draw_clipped_layers(device, gpu, &self.shapes, &self.text, size, &layers)
    }
}

/// The offset card's texts, as after a play that was 4 ms late, or before any.
fn offset_texts(localizer: &Localizer, matching: bool) -> slam_ui::player_loader::LoaderOffset {
    let format = |key: &str, ms: i64| {
        let mut args = slam_ui::i18n::FluentArgs::new();
        args.set("ms", ms);
        Arc::from(localizer.format(key, Some(&args)).into_owned())
    };
    if matching {
        slam_ui::player_loader::LoaderOffset {
            button: format("player-loader-offset-match", -4),
            matched: format("player-loader-offset-matched", -4),
            note: format("player-loader-offset-late", 4),
        }
    } else {
        slam_ui::player_loader::LoaderOffset {
            note: format("player-loader-offset-none", 0),
            ..Default::default()
        }
    }
}

/// A warm, soft picture that stands in for a beatmap's background.
pub(super) fn backdrop_image(width: u32, height: u32) -> Image {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let u = x as f32 / width as f32;
            let v = y as f32 / height as f32;
            let blob = (-((u - 0.5).powi(2) * 6.0 + (v - 0.45).powi(2) * 4.0)).exp();
            let r = 0.45 + 0.35 * blob;
            let g = 0.08 + 0.18 * blob;
            let b = 0.18 + 0.12 * (1.0 - v);
            for c in [r, g, b] {
                pixels.push((c.clamp(0.0, 1.0) * 255.0) as u8);
            }
            pixels.push(255);
        }
    }
    Image {
        size: Extent::new(width, height),
        pixels,
    }
}
