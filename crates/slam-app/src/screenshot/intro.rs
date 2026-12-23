//! Screenshots of the startup intro over the menu (ADR-0114) at fixed times since its
//! start, drawn as the shell draws them, on the same headless OpenGL as the plays'.

use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_engine::gl::SdlGlSurface;
use slam_input::{InputWindow, PriorityRequest};
use slam_render::atlas::{Atlas, AtlasRegion};
use slam_render::gl::{GlDebug, GlDevice};
use slam_render::shape::{SHAPE_LAYOUT, ShapeBatch};
use slam_render::sprite::{DEFAULT_SLOTS, Projection, SpriteBatch, SpriteRenderer};
use slam_render::textures::Textures;
use slam_render::{Color, Device, Extent, TextureFormat, shaders};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::i18n::Localizer;
use slam_ui::intro::{IntroFrame, IntroKind, IntroSnapshot, IntroView};
use slam_ui::menu::{MainMenu, MenuLabels, MenuLayout, MenuView};
use slam_ui::screen::Pose;
use slam_ui::theme::{ColourScheme, Theme};

use super::{Frame, LOAD_TIMEOUT, REFERENCE_RENDERER};
use crate::panel_layers::PanelLayer;

pub(crate) type Gl = GlDevice<SdlGlSurface>;

/// Draws the intro over the menu at each of `times_ms` since its start, on a
/// `size` window, in English and in the colours of `scheme`. Opens SDL video: one call at a time in a process, on its
/// main thread. `any_renderer` as in [`super::Shots`].
pub fn render_intro(
    times_ms: &[u64],
    size: (u32, u32),
    scheme: ColourScheme,
    any_renderer: bool,
) -> Result<Vec<Frame>, String> {
    let times = times_ms.to_vec();
    let extent = Extent::new(size.0, size.1);
    with_headless_gl(size, move |device| {
        draw_on(device, &times, extent, scheme, any_renderer, false)
    })
}

/// [`render_intro`] for the exit from the menu (ADR-0257).
pub fn render_outro(times_ms: &[u64], size: (u32, u32)) -> Result<Vec<Frame>, String> {
    let times = times_ms.to_vec();
    let extent = Extent::new(size.0, size.1);
    let scheme = ColourScheme::default();
    with_headless_gl(size, move |device| {
        draw_on(device, &times, extent, scheme, false, true)
    })
}

/// Runs `work` on the draw thread with an OpenGL device of a headless window of `size`.
/// Opens SDL video: one call at a time in a process, on its main thread.
pub(crate) fn with_headless_gl<T: Send + 'static>(
    size: (u32, u32),
    work: impl FnOnce(&mut Gl) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (width, height) = size;
    let to_i32 = |v: u32| i32::try_from(v).map_err(|_| format!("size {v} is too large"));
    let mut window =
        InputWindow::new_headless_opengl("SLAM screenshot", to_i32(width)?, to_i32(height)?)
            .map_err(|e| e.to_string())?;
    let context = window
        .create_gl_context_with(PriorityRequest::Default)
        .map_err(|e| e.to_string())?;
    // The shell's frames in a debug build are big: the default 2 MiB is not enough for it.
    let worker = std::thread::Builder::new()
        .stack_size(DRAW_STACK)
        .spawn(move || {
            let mut device = match GlDevice::new(SdlGlSurface(context), GlDebug::Off) {
                Ok(device) => device,
                Err(e) => return (Err(format!("OpenGL: {e}")), None),
            };
            let result = work(&mut device);
            match device.into_surface() {
                Ok(surface) => (result, Some(surface)),
                Err(e) => (result.and(Err(format!("releasing the context: {e}"))), None),
            }
        });
    let (result, surface) = worker
        .map_err(|e| format!("the draw thread did not start: {e}"))?
        .join()
        .map_err(|_| "the draw thread panicked".to_owned())?;
    drop(surface);
    drop(window);
    result
}

/// Stack of the thread the frames are drawn on.
pub(super) const DRAW_STACK: usize = 32 << 20;

/// The GPU side: textures and the three sprite renderers the shell draws with.
pub(crate) struct Gpu {
    pub(crate) textures: Textures<<Gl as Device>::Texture>,
    pub(crate) white: AtlasRegion,
    /// The logo's images (ADR-0186).
    pub(crate) logo: Option<slam_ui::menu::LogoArt>,
    pub(crate) shapes: SpriteRenderer<Gl>,
    pub(crate) text: SpriteRenderer<Gl>,
    pub(crate) outlines: SpriteRenderer<Gl>,
}

impl Gpu {
    pub(crate) fn new(device: &mut Gl) -> Result<Gpu, String> {
        let mut textures = Textures::with_capacity(8);
        let mut atlas = Atlas::new(Extent::new(64, 64), TextureFormat::Rgba8);
        let white = atlas
            .add(device, &mut textures, Extent::new(8, 8), &[255; 8 * 8 * 4])
            .map_err(|e| e.to_string())?;
        let logo = crate::logo_art::upload(device, &mut textures).map(|(_, art)| art);
        let renderer = |device: &mut Gl, shader| {
            SpriteRenderer::with_shader(device, DEFAULT_SLOTS, shader).map_err(|e| e.to_string())
        };
        Ok(Gpu {
            textures,
            white,
            logo,
            shapes: SpriteRenderer::with_layout(
                device,
                DEFAULT_SLOTS,
                &shaders::UI_SHAPE,
                SHAPE_LAYOUT,
            )
            .map_err(|e| e.to_string())?,
            text: renderer(device, &shaders::MSDF)?,
            outlines: renderer(device, &shaders::MSDF_OUTLINE)?,
        })
    }

    pub(crate) fn destroy(mut self, device: &mut Gl) {
        self.shapes.destroy(device);
        self.text.destroy(device);
        self.outlines.destroy(device);
        for texture in self.textures.drain() {
            device.destroy_texture(texture);
        }
    }
}

/// The views and their batches.
struct Views {
    glyphs: GlyphCache,
    menu: MenuView,
    intro: IntroView,
    shapes: ShapeBatch,
    text: SpriteBatch,
    outlines: SpriteBatch,
}

fn draw_on(
    device: &mut Gl,
    times: &[u64],
    size: Extent,
    scheme: ColourScheme,
    any_renderer: bool,
    leaving: bool,
) -> Result<Vec<Frame>, String> {
    let driver = device.driver_info();
    if !any_renderer && !driver.contains(REFERENCE_RENDERER) {
        return Err(format!(
            "the references are drawn on {REFERENCE_RENDERER}, not {driver}"
        ));
    }
    let theme = Theme::new(scheme, 1.0);
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
    let text = |key: &str| localizer.format(key, None).into_owned();
    let labels = MenuLabels {
        links: Default::default(),
        title: text("menu-title"),
        idle_hint: text("menu-idle-hint"),
        exit_hold: text("menu-exit-hold"),
        exit_release: text("menu-exit-release"),
        buttons: [
            text("menu-play-button"),
            text("menu-settings-button"),
            text("menu-exit-button"),
            text("menu-skins-button"),
        ],
    };
    let mut views = Views {
        glyphs: glyph_atlas(
            Arc::clone(&registry),
            &GlyphAtlasConfig::new(device.limits()),
        )
        .map_err(|e| e.to_string())?,
        menu: MenuView::new(Arc::clone(&registry), theme, &labels),
        intro: IntroView::new(&registry, theme),
        shapes: ShapeBatch::with_capacity(64),
        text: SpriteBatch::with_capacity(64),
        outlines: SpriteBatch::with_capacity(64),
    };
    let mut gpu = Gpu::new(device)?;
    let frames = times
        .iter()
        .map(|&ms| {
            let snapshot = IntroSnapshot {
                kind: IntroKind::Rifts,
                elapsed_ns: ms * 1_000_000,
                exit: 0.0,
                skipped: false,
            };
            settle(
                device,
                &mut gpu,
                &mut views,
                |views| &mut views.glyphs,
                theme.background,
                size,
                |device, gpu, views| draw_frame(device, gpu, views, &snapshot, size, leaving),
            )
            .map_err(|e| format!("{ms} ms: {e}"))
        })
        .collect();
    gpu.destroy(device);
    frames
}

/// Draws a frame with `draw` until every glyph of `glyphs(state)` is in and two frames in
/// a row are the same, and gives that frame.
pub(crate) fn settle<S>(
    device: &mut Gl,
    gpu: &mut Gpu,
    state: &mut S,
    glyphs: fn(&mut S) -> &mut GlyphCache,
    background: Color,
    size: Extent,
    mut draw: impl FnMut(&mut Gl, &mut Gpu, &mut S) -> Result<(), String>,
) -> Result<Frame, String> {
    let deadline = Instant::now() + LOAD_TIMEOUT;
    let mut last: Option<Vec<u8>> = None;
    loop {
        let drawn = device.begin_frame(background);
        if drawn != size {
            return Err(format!("drew {drawn:?}, not {size:?}"));
        }
        glyphs(state).process(device, &mut gpu.textures);
        let loaded = glyphs(state).all_ready();
        draw(device, gpu, state)?;
        let pixels = loaded.then(|| device.read_frame(size));
        device.present().map_err(|e| e.to_string())?;
        if let Some(pixels) = pixels {
            if last.as_ref() == Some(&pixels) {
                return Ok(Frame {
                    width: size.width,
                    height: size.height,
                    pixels,
                });
            }
            last = Some(pixels);
        }
        if Instant::now() > deadline {
            return Err("glyphs did not load or frames keep changing".to_owned());
        }
        if !loaded {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Draws `shapes`, then `text`; in two layers when `split` gives where the second starts in
/// them, as the game draws the song select's mod panel over the list's texts (ADR-0152).
pub(crate) fn draw_layers(
    device: &mut Gl,
    gpu: &mut Gpu,
    shapes: &ShapeBatch,
    text: &SpriteBatch,
    size: Extent,
    split: Option<(u32, u32)>,
) -> Result<(), String> {
    let (shapes_at, text_at) = split.unwrap_or((shapes.len() as u32, text.len() as u32));
    let end = (shapes.len() as u32, text.len() as u32);
    let layers = [
        PanelLayer {
            shapes_end: shapes_at,
            text_end: text_at,
            clip: None,
        },
        PanelLayer {
            shapes_end: end.0,
            text_end: end.1,
            clip: None,
        },
    ];
    draw_clipped_layers(device, gpu, shapes, text, size, &layers)
}

/// Draws `layers` one after another, each one's shapes then its text, with the scissor the
/// layer asks for, as the game's frame does (ADR-0211). The last layer should end at the
/// batches' ends.
pub(crate) fn draw_clipped_layers(
    device: &mut Gl,
    gpu: &mut Gpu,
    shapes: &ShapeBatch,
    text: &SpriteBatch,
    size: Extent,
    layers: &[PanelLayer],
) -> Result<(), String> {
    draw_clipped_layers_with(device, gpu, shapes, text, size, layers, &[])
}

/// [`draw_clipped_layers`] with `extra`, textures outside the atlas the shapes may name
/// (the miss preview's picture, ADR-0249).
pub(crate) fn draw_clipped_layers_with(
    device: &mut Gl,
    gpu: &mut Gpu,
    shapes: &ShapeBatch,
    text: &SpriteBatch,
    size: Extent,
    layers: &[PanelLayer],
    extra: &[(slam_render::textures::TextureId, &<Gl as Device>::Texture)],
) -> Result<(), String> {
    for renderer in [&mut gpu.shapes, &mut gpu.text, &mut gpu.outlines] {
        renderer.begin_frame();
    }
    let projection = Projection::pixels(size);
    let textures = &gpu.textures;
    let texture = |id| match extra.iter().find(|(extra, _)| *extra == id) {
        Some((_, picture)) => Some(*picture),
        None => textures.get(id),
    };
    let err = |e: slam_render::sprite::SpriteError| e.to_string();
    let uploaded = gpu
        .shapes
        .upload(device, shapes, &projection, texture)
        .map_err(err)?;
    let uploaded_text = gpu
        .text
        .upload(device, text, &projection, texture)
        .map_err(err)?;
    let mut from = (0, 0);
    for layer in layers {
        if layer.clip.is_some() {
            device.set_scissor(layer.clip);
        }
        gpu.shapes
            .draw_range(device, &uploaded, shapes, from.0..layer.shapes_end, texture)
            .map_err(err)?;
        gpu.text
            .draw_range(
                device,
                &uploaded_text,
                text,
                from.1..layer.text_end,
                texture,
            )
            .map_err(err)?;
        if layer.clip.is_some() {
            device.set_scissor(None);
        }
        from = (layer.shapes_end, layer.text_end);
    }
    Ok(())
}

/// The menu, then the intro over it, as the shell's frame draws them.
fn draw_frame(
    device: &mut Gl,
    gpu: &mut Gpu,
    views: &mut Views,
    snapshot: &IntroSnapshot,
    size: Extent,
    leaving: bool,
) -> Result<(), String> {
    let (width, height) = (size.width as f32, size.height as f32);
    views.shapes.clear();
    views.text.clear();
    views.outlines.clear();
    views
        .menu
        .set_logo_hidden(!leaving && snapshot.hides_menu_logo());
    let layout = MenuLayout::new(width, height, &Theme::default());
    views.menu.push(
        &mut views.shapes,
        &mut views.text,
        &mut views.glyphs,
        width,
        height,
        &MainMenu::new().snapshot(&layout, 0),
        Pose::SHOWN,
        gpu.white,
        gpu.logo.as_ref(),
    );
    let menu = (views.shapes.len() as u32, views.text.len() as u32);
    if leaving {
        let theme = Theme::default();
        let logo = Some(MenuLayout::new(width, height, &theme).logo_alone());
        slam_ui::outro::push_outro(
            &mut views.shapes,
            &theme,
            gpu.white,
            gpu.logo.as_ref(),
            logo,
            width,
            height,
            snapshot.elapsed_ns,
        );
    } else {
        views.intro.push(
            &mut views.shapes,
            &mut views.text,
            &mut views.glyphs,
            snapshot,
            &IntroFrame {
                width,
                height,
                white: gpu.white,
                art: gpu.logo.as_ref(),
                logo: None,
                over_desktop: false,
            },
        );
    }
    for renderer in [&mut gpu.shapes, &mut gpu.text, &mut gpu.outlines] {
        renderer.begin_frame();
    }
    let projection = Projection::pixels(size);
    let textures = &gpu.textures;
    let texture = |id| textures.get(id);
    let err = |e: slam_render::sprite::SpriteError| e.to_string();
    let shapes = gpu
        .shapes
        .upload(device, &views.shapes, &projection, texture)
        .map_err(err)?;
    let text = gpu
        .text
        .upload(device, &views.text, &projection, texture)
        .map_err(err)?;
    // Each layer's shapes, then its text: the menu, then the intro.
    let ranges = [
        (0..menu.0, 0..menu.1),
        (
            menu.0..views.shapes.len() as u32,
            menu.1..views.text.len() as u32,
        ),
    ];
    for (shape_range, text_range) in ranges {
        gpu.shapes
            .draw_range(device, &shapes, &views.shapes, shape_range, texture)
            .map_err(err)?;
        gpu.text
            .draw_range(device, &text, &views.text, text_range, texture)
            .map_err(err)?;
    }
    if !views.outlines.is_empty() {
        let outlines = gpu
            .outlines
            .upload(device, &views.outlines, &projection, texture)
            .map_err(err)?;
        gpu.outlines
            .draw_range(
                device,
                &outlines,
                &views.outlines,
                0..views.outlines.len() as u32,
                texture,
            )
            .map_err(err)?;
    }
    Ok(())
}
