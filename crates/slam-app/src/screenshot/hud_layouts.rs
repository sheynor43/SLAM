//! Screenshots of the HUD layouts screen (ADR-0252) with its pictures made as the game makes
//! them, for comparing it with `docs/design/mockups/hudlayouts-v2.png`. There are no
//! references: the frames are looked at, not compared.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::{Device, Extent};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::hud_screen::{
    self, Badge, HudFrame, HudMeasure, HudScreen, HudScreenLabels, HudScreenView, LayoutRow,
    Picture, ScreenLayout,
};
use slam_ui::i18n::{FluentArgs, Localizer};
use slam_ui::settings_screen::SettingsInput;
use slam_ui::theme::Theme;

use super::intro::{Gl, Gpu, draw_clipped_layers_with, settle, with_headless_gl};
use super::{Frame, LOAD_TIMEOUT, REFERENCE_RENDERER, Shots};
use crate::hud_layouts::sprites::SkinRef;
use crate::hud_layouts::{LayoutId, LayoutStore, lazer};
use crate::hud_preview::{self, Job, MAX_THUMBS, Pictures, Shown, Stand, Wanted};
use crate::loader::LoaderConfig;

/// When the frames are drawn: the entrance is long over.
const NOW_NS: u64 = 60_000_000_000;

struct State {
    glyphs: GlyphCache,
    view: HudScreenView,
    frame: HudFrame,
    pictures: Pictures<Gl>,
    shapes: ShapeBatch,
    text: SpriteBatch,
}

/// The screen at rest and with the skins' list open, over a store of two copies.
pub(super) fn render(shots: &Shots) -> Result<Vec<(String, Frame)>, String> {
    let shots = shots.clone();
    with_headless_gl(shots.size, move |device| {
        let driver = device.driver_info();
        if !shots.any_renderer && !driver.contains(REFERENCE_RENDERER) {
            return Err(format!("not {REFERENCE_RENDERER}: {driver}"));
        }
        let mut gpu = Gpu::new(device)?;
        let root = std::env::temp_dir().join(format!("slam-hud-shots-{}", std::process::id()));
        let frames = shoot(device, &mut gpu, &shots, root.clone());
        let _ = std::fs::remove_dir_all(root);
        gpu.destroy(device);
        frames
    })
}

fn shoot(
    device: &mut Gl,
    gpu: &mut Gpu,
    shots: &Shots,
    root: PathBuf,
) -> Result<Vec<(String, Frame)>, String> {
    let size = Extent::new(shots.size.0, shots.size.1);
    let (width, height) = (size.width as f32, size.height as f32);
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = Arc::new(Localizer::builtin().map_err(|e| e.to_string())?);
    localizer
        .set_language(&shots.language)
        .map_err(|e| e.to_string())?;
    let text = |key: &str| localizer.format(key, None).into_owned();
    let skin = shots.settings.skin.clone();
    let skin_name = skin
        .as_ref()
        .and_then(|dir| std::fs::canonicalize(dir).ok())
        .and_then(|dir| Some(dir.file_name()?.to_string_lossy().into_owned()));

    // The two built-in layouts and a copy with and without the skin's sprites.
    let store = LayoutStore::new(root).with_skin(skin.clone());
    let from = LayoutId::parse("builtin:skin").ok_or("no built-in layout")?;
    let taken = store.with_sprites_of(SkinRef {
        dir: skin.clone(),
        profile: None,
    });
    let error = |e: crate::hud_layouts::StoreError| e.to_string();
    taken.duplicate(&from, "HUD 1").map_err(error)?;
    let stable = LayoutId::parse("builtin:stable").ok_or("no built-in layout")?;
    store.duplicate(&stable, "HUD 2").map_err(error)?;
    let entries = store.list();
    let elements = skin.as_deref().and_then(lazer::of_skin);
    let rows: Arc<[LayoutRow]> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| LayoutRow {
            name: match i {
                0 => text("hud-layout-builtin-stable"),
                1 => text("hud-layout-builtin-skin"),
                _ => e.name.clone(),
            },
            note: match (i, &elements) {
                (0, _) => text("hud-layouts-about-stable"),
                (1, Some(layout)) => {
                    let mut args = FluentArgs::new();
                    args.set("skin", skin_name.clone().unwrap_or_default());
                    args.set("count", layout.gameplay.len());
                    localizer
                        .format("hud-layouts-about-skin", Some(&args))
                        .into_owned()
                }
                (1, None) => text("hud-layouts-about-skin-none"),
                _ if e.independent => text("hud-layouts-about-independent"),
                _ => text("hud-layouts-about-skin-sprites"),
            },
            badge: match (e.builtin, e.independent) {
                (true, _) => Badge::FollowsSkin,
                (false, true) => Badge::Independent,
                (false, false) => Badge::SkinSprites,
            },
            builtin: e.builtin,
        })
        .collect();

    let (mut link, pictures) = hud_preview::spawn(LoaderConfig {
        settings: shots.settings.clone(),
        limits: device.limits(),
        registry: Arc::clone(&registry),
        localizer: Arc::clone(&localizer),
        replays: None,
        scores: None,
        hud_layouts: Some(store),
        details: None,
        previews: None,
    })
    .map_err(|e| e.to_string())?;
    link.show(Job {
        map: shots.map.clone(),
        start_ms: shots.times[0],
        follows: false,
        palette: Default::default(),
        options: crate::loader::PlayOptions {
            skin,
            game_scale: shots.settings.game_scale,
            dim: shots.settings.dim,
            ..crate::shell::live::play_options(&crate::settings::Settings::default())
        },
        sample_rate: shots.settings.sample_rate,
        layouts: entries
            .iter()
            .map(|e| Shown::Stored(e.id.clone()))
            .collect(),
        revision: 0,
    });

    let labels = HudScreenLabels::from_localizer(&localizer);
    let mut measure = HudMeasure::new(Arc::clone(&registry), &theme, &labels);
    let layout = ScreenLayout::new(width, height, &theme, &mut measure, &rows, false);
    let mut screen = HudScreen::new(0);
    let count = rows.len();
    screen.set_rows(rows, Some(1), 1);
    let skins = std::iter::once(text("settings-option-default-skin"))
        .chain(skin_name)
        .chain((1..12).map(|n| format!("Skin {n}")))
        .map(String::into_boxed_str)
        .collect();
    screen.set_skins(skins, 1);
    let mut state = State {
        glyphs: glyph_atlas(
            Arc::clone(&registry),
            &GlyphAtlasConfig::new(device.limits()),
        )
        .map_err(|e| e.to_string())?,
        view: HudScreenView::new(registry, theme, &labels),
        frame: screen.frame(),
        pictures: Pictures::new(pictures),
        shapes: ShapeBatch::with_capacity(4096),
        text: SpriteBatch::with_capacity(16384),
    };
    let picture = layout.picture_rect();
    let whole = |v: f32| v.round() as u32;
    let [thumb_w, thumb_h] = hud_screen::thumb_size(width, height, &theme);
    let wanted = Wanted {
        selected: 1,
        instead: 0,
        picture: Extent::new(whole(picture.width), whole(picture.height)),
        thumb: Extent::new(whole(thumb_w), whole(thumb_h)),
        at_ms: (shots.times[0] >= 0.0).then_some(shots.times[0] + 2_000.0),
        music: None,
        component: None,
        places: None,
    };
    let start = Instant::now();
    let all = (1u64 << count) - 1;
    while link.stand() != Stand::Ready(all) {
        if start.elapsed() > LOAD_TIMEOUT || link.stand() == Stand::Nothing {
            return Err(format!("the pictures stand at {:?}", link.stand()));
        }
        let now_ns = start.elapsed().as_nanos() as u64;
        state.pictures.frame(device, Some(wanted), now_ns);
        std::thread::sleep(Duration::from_millis(2));
    }
    tracing::info!("the pictures took {:?}", start.elapsed());
    // Once more, with the selected layout's HUD back, on a quarter of the loop.
    let later = start.elapsed().as_nanos() as u64 + 2_000_000_000;
    for _ in 0..3 {
        state.pictures.frame(device, Some(wanted), later);
    }
    screen.set_picture(Picture::Ready, 0);
    screen.set_thumbs(all);
    let mut frames = Vec::new();
    for name in ["layouts", "layouts-skins"] {
        if name == "layouts-skins" {
            let [x, y] = layout.skin_button().centre();
            screen.input(SettingsInput::PointerPress { x, y }, &layout, 0);
        }
        state.frame = screen.frame();
        let frame = settle(
            device,
            gpu,
            &mut state,
            |state| &mut state.glyphs,
            theme.background,
            size,
            |device, gpu, state| state.draw(device, gpu, size),
        )?;
        frames.push((name.to_owned(), frame));
    }
    link.clear();
    state.pictures.clear(device);
    Ok(frames)
}

impl State {
    fn draw(&mut self, device: &mut Gl, gpu: &mut Gpu, size: Extent) -> Result<(), String> {
        self.shapes.clear();
        self.text.clear();
        let split = self.view.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            &self.frame,
            size.width as f32,
            size.height as f32,
            1.0,
            slam_ui::screen::Stage::Rest,
            gpu.white,
            None,
            NOW_NS,
        );
        let layer = |(shapes, text): (usize, usize)| crate::panel_layers::PanelLayer {
            shapes_end: shapes as u32,
            text_end: text as u32,
            clip: None,
        };
        let end = (self.shapes.len(), self.text.len());
        let layers: Vec<_> = split.into_iter().chain([end]).map(layer).collect();
        let mut extra: Vec<_> = (0..MAX_THUMBS)
            .filter_map(|i| {
                Some((
                    hud_screen::thumb_texture(i),
                    self.pictures.thumb(device, i)?,
                ))
            })
            .collect();
        extra.extend(
            self.pictures
                .picture(device)
                .map(|picture| (hud_screen::PREVIEW_TEXTURE, picture)),
        );
        draw_clipped_layers_with(device, gpu, &self.shapes, &self.text, size, &layers, &extra)
    }
}
