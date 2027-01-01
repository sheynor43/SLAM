//! Screenshots of the results layouts (ADR-0301): the layouts screen in its results mode,
//! the editor on a results layout, and the results screen in a layout of the player's own.
//! There are no references: the frames are looked at, not compared.

use std::sync::Arc;

use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::{Device, Extent};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::hud_editor::{
    Drawn, EditorInput, EditorKind, EditorLabels, EditorLayout, EditorMeasure, EditorScreen,
    EditorStart, EditorView, PointerButton, Source,
};
use slam_ui::hud_layout::LayoutElement;
use slam_ui::hud_screen::{Badge, HudFrame, HudScreen, HudScreenView, LayoutRow, Picture};
use slam_ui::i18n::Localizer;
use slam_ui::menu::Rect;
use slam_ui::results::board::Card;
use slam_ui::results::images::ImageFrames;
use slam_ui::results::parts::{BoardLayout, Part, builtin_section};
use slam_ui::results::picture::{BoardPicture, Painter, Sample};
use slam_ui::results::{Results, ResultsSnapshot, ResultsView};
use slam_ui::screen::{Pose, Stage};
use slam_ui::theme::Theme;

use super::intro::{
    Gl, Gpu, draw_clipped_layers, draw_clipped_layers_with, settle, with_headless_gl,
};
use super::{Frame, REFERENCE_RENDERER};
use crate::settings::Settings;
use crate::shell::Rows;
use crate::shell::language::interface_views;

/// When the frames are drawn: the entrances are long over.
const NOW_NS: u64 = 60_000_000_000;

/// The size of the sticker of the frames, pixels.
const STICKER: u32 = 220;

/// The player's own picture of the frames: a round badge.
fn sticker_image() -> slam_render::image::Image {
    let size = STICKER;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    let c = size as f32 / 2.0;
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let r = (dx * dx + dy * dy).sqrt() / c;
            let angle = dy.atan2(dx);
            // Five points round the middle.
            let star = 0.42 + 0.16 * (angle * 5.0 + 1.57).cos();
            let (rgb, a) = if r > 1.0 {
                ([0.0, 0.0, 0.0], 0.0)
            } else if r > 0.9 {
                ([1.0, 1.0, 1.0], 1.0)
            } else if r < star {
                ([1.0, 0.86, 0.35], 1.0)
            } else {
                let t = (dy / c + 1.0) / 2.0;
                ([0.62 + 0.3 * t, 0.36 - 0.1 * t, 0.98 - 0.25 * t], 1.0)
            };
            for v in rgb {
                pixels.push((v * 255.0) as u8);
            }
            pixels.push((a * 255.0) as u8);
        }
    }
    slam_render::image::Image {
        size: Extent::new(size, size),
        pixels,
    }
}

/// The player's own layout of the frames: SLAM's parts with the left column moved to the
/// right edge, the cards to the left, the misses card turned a little, the timing card in
/// colours of its own, and a picture of the player's own over the column's corner.
pub fn own_section(theme: &Theme) -> Vec<LayoutElement> {
    // Screen units of 1080 / 480 pixels: the column is 600 px wide, 40 px from the edge;
    // the cards start 18 px after it.
    let unit = 1080.0 / 480.0;
    let column = (1920.0 - 2.0 * 40.0 - 600.0) / unit;
    let cards = (600.0 + 18.0) / unit;
    let mut section = builtin_section(1920.0, 1080.0, theme);
    for e in &mut section {
        let Some(part) = Part::of(&e.component) else {
            continue;
        };
        match part {
            Part::Footer => {}
            Part::Card(card) => {
                e.position[0] -= cards;
                if card == Card::Misses {
                    e.rotation = -3.0;
                }
                // The timing card in colours of its own (ADR-0313).
                if card == Card::Timing {
                    use slam_ui::results::grade::{HUE, SATURATION};
                    e.properties.insert(HUE.into(), 150.0.into());
                    e.properties.insert(SATURATION.into(), 1.3.into());
                }
            }
            _ => e.position[0] += column,
        }
    }
    let mut sticker = LayoutElement::new(
        slam_ui::hud_layout::ComponentKind::Unknown("osu.Game.Skinning.SkinnableSprite".into()),
        slam_ui::hud_layout::Anchor::BottomRight,
        [-96.0, -92.0],
    );
    sticker.origin = slam_ui::hud_layout::Anchor::Centre;
    sticker.rotation = -10.0;
    sticker.sprite = Some("sticker".to_owned());
    sticker
        .properties
        .insert(slam_play::hud::SPRITE_NAME.to_owned(), "sticker.png".into());
    section.push(sticker);
    section
}

/// Draws the frames, each `size` big: on Mesa's llvmpipe unless `any_renderer`.
pub fn render_results_layouts(
    size: (u32, u32),
    any_renderer: bool,
) -> Result<Vec<(String, Frame)>, String> {
    let extent = Extent::new(size.0, size.1);
    with_headless_gl(size, move |device| {
        let driver = device.driver_info();
        if !any_renderer && !driver.contains(REFERENCE_RENDERER) {
            return Err(format!("not {REFERENCE_RENDERER}: {driver}"));
        }
        let mut gpu = Gpu::new(device)?;
        let mut frames = Vec::new();
        for language in ["ru", "en"] {
            for (name, which) in [
                ("layouts", Which::Screen(false)),
                ("layouts-lazer", Which::Screen(true)),
                ("editor", Which::Editor(false)),
                ("own-screen", Which::Results(false, 0.0)),
                ("argon-editor", Which::Editor(true)),
                ("argon-screen", Which::Results(true, 0.0)),
                ("argon-scrolling", Which::Results(true, 0.55)),
                ("argon-statistics", Which::Results(true, 1.0)),
            ] {
                let name = format!("{name}-{language}");
                if !super::settings::wanted(&name) {
                    continue;
                }
                match shoot(device, &mut gpu, extent, language, which) {
                    Ok(frame) => frames.push((name, frame)),
                    Err(e) => {
                        gpu.destroy(device);
                        return Err(format!("{name}: {e}"));
                    }
                }
            }
        }
        gpu.destroy(device);
        Ok(frames)
    })
}

#[derive(Clone, Copy)]
enum Which {
    /// With "As in lazer" selected (lazer's Argon panels) or the own one.
    Screen(bool),
    /// With lazer's Argon panels (ADR-0307) or the own section.
    Editor(bool),
    /// lazer's or the own section, with lazer's statistics page scrolled in this far.
    Results(bool, f32),
}

enum Drawing {
    Screen {
        view: Box<HudScreenView>,
        frame: Box<HudFrame>,
        pictures: Vec<Arc<[LayoutElement]>>,
        selected: usize,
    },
    Editor {
        view: Box<EditorView>,
        frame: Box<slam_ui::hud_editor::EditorFrame>,
        board: Arc<[LayoutElement]>,
    },
    Results {
        view: Box<ResultsView>,
        snapshot: Box<ResultsSnapshot>,
    },
}

struct State {
    images: ImageFrames,
    _requests: slam_render::upload::TextureRequests,
    _uploads: slam_render::upload::TextureUploads,
    glyphs: GlyphCache,
    drawing: Drawing,
    picture: Box<BoardPicture>,
    sample: Sample,
    shapes: ShapeBatch,
    text: SpriteBatch,
}

fn shoot(
    device: &mut Gl,
    gpu: &mut Gpu,
    size: Extent,
    language: &str,
    which: Which,
) -> Result<Frame, String> {
    let (width, height) = (size.width as f32, size.height as f32);
    let settings = Settings::default();
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
    localizer
        .set_language(language)
        .map_err(|e| e.to_string())?;
    let text = |key: &str| localizer.format(key, None).into_owned();
    let views = interface_views(
        &registry,
        theme,
        &localizer,
        &Rows::new(&settings),
        &settings,
    );
    let slam: Arc<[LayoutElement]> = builtin_section(1920.0, 1080.0, &theme).into();
    let own: Arc<[LayoutElement]> = own_section(&theme).into();
    let sticker = own.len() - 1;
    let argon: Arc<[LayoutElement]> = slam_ui::results::argon::builtin_argon_section().into();
    let mut drawing = match which {
        Which::Screen(lazer) => {
            let row = |name: String, note: &str, badge, builtin| LayoutRow {
                name,
                note: text(note),
                badge,
                builtin,
            };
            let rows: Arc<[LayoutRow]> = vec![
                row(
                    text("settings-option-results-layout-stable"),
                    "results-layouts-about-stable",
                    Badge::FollowsSkin,
                    true,
                ),
                row(
                    text("settings-option-results-layout-skin"),
                    "results-layouts-about-skin",
                    Badge::FollowsSkin,
                    true,
                ),
                row(
                    text("settings-option-results-layout-slam"),
                    "results-layouts-about-slam",
                    Badge::Independent,
                    true,
                ),
                row(
                    match language {
                        "ru" => "Мой экран".to_owned(),
                        _ => "My screen".to_owned(),
                    },
                    "results-layouts-about-own",
                    Badge::Independent,
                    false,
                ),
            ]
            .into();
            let mut screen = HudScreen::new(0);
            let selected = if lazer { 1 } else { 3 };
            screen.set_rows(rows, Some(3), selected);
            screen.set_picture(Picture::Ready, 0);
            screen.set_results(true);
            Drawing::Screen {
                view: Box::new(views.hud_layouts),
                frame: Box::new(screen.frame()),
                pictures: vec![
                    Arc::clone(&slam),
                    Arc::clone(&argon),
                    slam,
                    Arc::clone(&own),
                ],
                selected,
            }
        }
        Which::Editor(lazer) => {
            let own = if lazer { Arc::clone(&argon) } else { own };
            let labels = EditorLabels::from_localizer(&localizer);
            let mut measure = EditorMeasure::new(Arc::clone(&registry), &theme, &labels);
            let mut screen = EditorScreen::new(
                EditorStart {
                    title: match language {
                        "ru" => "Мой экран".to_owned(),
                        _ => "My screen".to_owned(),
                    },
                    source: Source::Own,
                    elements: own.to_vec(),
                    game_scale: theme.ui_scale,
                    kind: EditorKind::Results,
                },
                0,
            );
            screen.set_picture_ready(true, 0);
            screen.set_thumbnails(true);
            let layout = EditorLayout::new(width, height, &theme, &mut measure, &screen.frame());
            screen.poll(&layout, 1);
            let layout = EditorLayout::new(width, height, &theme, &mut measure, &screen.frame());
            // The parts' boxes, as the shell gives them.
            let canvas = screen.document().canvas();
            let board = BoardLayout::from_section(&own, canvas.width, canvas.height, &theme);
            let mut accuracy = None;
            for part in board.parts() {
                let Some(index) = part.element else { continue };
                let origin = own[index].origin.fraction();
                let pivot = [origin[0] * part.size[0], origin[1] * part.size[1]];
                screen.set_drawn(
                    index,
                    Drawn {
                        size: part.size,
                        origin: part.map.apply(pivot),
                    },
                );
                let picked = if lazer {
                    Part::Argon(slam_ui::results::argon::ArgonPanel::Statistics)
                } else {
                    Part::Accuracy
                };
                if part.part == picked {
                    accuracy = Some(part.map.apply([part.size[0] / 2.0, part.size[1] / 2.0]));
                }
            }
            for image in board.images() {
                let size = [STICKER as f32, STICKER as f32];
                let (own_px, map) = board.image_place(image, size, theme.ui_scale);
                let origin = own[image.element].origin.fraction();
                screen.set_drawn(
                    image.element,
                    Drawn {
                        size: own_px,
                        origin: map.apply([origin[0] * own_px[0], origin[1] * own_px[1]]),
                    },
                );
            }
            // The accuracy part picked by a click.
            let rect = layout.canvas_settled();
            if let Some([x, y]) = accuracy {
                let (x, y) = (rect.x + x, rect.y + y);
                screen.input(EditorInput::Move { x, y }, &layout, 2);
                screen.input(
                    EditorInput::Press {
                        x,
                        y,
                        button: PointerButton::Left,
                    },
                    &layout,
                    3,
                );
                screen.input(
                    EditorInput::Release {
                        button: PointerButton::Left,
                    },
                    &layout,
                    4,
                );
                screen.input(EditorInput::Move { x: 2.0, y: 2.0 }, &layout, 5);
            }
            Drawing::Editor {
                view: Box::new(views.hud_editor),
                frame: Box::new(screen.frame()),
                board: own,
            }
        }
        Which::Results(lazer, scrolled) => {
            let mut view = views.results;
            view.set_section(Some(if lazer { &argon } else { &own }));
            let sample = super::results::sample();
            let snapshot = Results::new(sample.data)
                .snapshot()
                .settled(Some(Arc::new(sample.detail)))
                .scrolled(scrolled);
            Drawing::Results {
                view: Box::new(view),
                snapshot: Box::new(snapshot),
            }
        }
    };
    // The sticker, uploaded before the frame.
    let config = slam_render::upload::TextureLoaderConfig {
        max_textures: 4,
        ..slam_render::upload::TextureLoaderConfig::new(device.limits())
    };
    let (mut requests, mut uploads) =
        slam_render::upload::texture_loader(&config).map_err(|e| e.to_string())?;
    let handle = requests
        .load_pixels(
            sticker_image(),
            slam_render::upload::TextureKind::Standalone,
        )
        .map_err(|e| format!("{:?}", e.reason))?;
    let deadline = std::time::Instant::now() + super::LOAD_TIMEOUT;
    let region = loop {
        uploads.process(device, &mut gpu.textures);
        if let slam_render::upload::TextureState::Ready(region) = uploads.get(handle) {
            break region;
        }
        if std::time::Instant::now() > deadline {
            return Err("the sticker did not load".to_owned());
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    let mut images = ImageFrames::default();
    images.push(
        sticker,
        slam_ui::results::images::ImageFrame {
            texture: region.texture,
            uv: region.uv,
            size: [STICKER as f32, STICKER as f32],
        },
    );
    if let Drawing::Results { view, .. } = &mut drawing {
        view.set_images(&images);
    }
    let mut state = State {
        images,
        _requests: requests,
        _uploads: uploads,
        glyphs: glyph_atlas(registry, &GlyphAtlasConfig::new(device.limits()))
            .map_err(|e| e.to_string())?,
        drawing,
        picture: views.results_picture,
        sample: super::results::sample(),
        shapes: ShapeBatch::with_capacity(4096),
        text: SpriteBatch::with_capacity(16384),
    };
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
        self.shapes.clear();
        self.text.clear();
        let white = gpu.white;
        let (picture, sample, images) = (&mut self.picture, &self.sample, &self.images);
        let split = match &mut self.drawing {
            Drawing::Screen {
                view,
                frame,
                pictures,
                selected,
            } => {
                let none = ImageFrames::default();
                let mut paint = |shapes: &mut ShapeBatch,
                                 text: &mut SpriteBatch,
                                 glyphs: &mut GlyphCache,
                                 rect: Rect,
                                 alpha: f32,
                                 row: Option<usize>| match row {
                    None => picture.push(
                        shapes,
                        text,
                        glyphs,
                        white,
                        &rect,
                        &pictures[*selected],
                        sample,
                        if *selected == 3 { images } else { &none },
                        alpha,
                    ),
                    Some(i) => {
                        if let Some(section) = pictures.get(i) {
                            picture.push_boxes(shapes, text, glyphs, white, &rect, section, alpha);
                        }
                    }
                };
                let painter: &mut Painter<'_> = &mut paint;
                view.push(
                    &mut self.shapes,
                    &mut self.text,
                    &mut self.glyphs,
                    frame,
                    width,
                    height,
                    1.0,
                    Stage::Rest,
                    white,
                    Some(painter),
                    NOW_NS,
                )
            }
            Drawing::Editor { view, frame, board } => {
                let mut paint = |shapes: &mut ShapeBatch,
                                 text: &mut SpriteBatch,
                                 glyphs: &mut GlyphCache,
                                 rect: Rect,
                                 alpha: f32,
                                 component: Option<usize>| {
                    use slam_ui::results::picture::{Thumbnail, thumbnail};
                    match component.map(thumbnail) {
                        Some(Some(Thumbnail::Part(part))) => picture.push_thumbnail(
                            shapes, text, glyphs, white, &rect, *part, sample, alpha,
                        ),
                        Some(_) => {}
                        None => picture.push(
                            shapes, text, glyphs, white, &rect, board, sample, images, alpha,
                        ),
                    }
                };
                let painter: &mut Painter<'_> = &mut paint;
                view.push(
                    &mut self.shapes,
                    &mut self.text,
                    &mut self.glyphs,
                    frame,
                    width,
                    height,
                    1.0,
                    Stage::Rest,
                    None,
                    white,
                    Some(painter),
                    NOW_NS,
                )
            }
            Drawing::Results { view, snapshot } => view.push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                width,
                height,
                snapshot,
                Pose {
                    opacity: 1.0,
                    offset: 0.0,
                    scale: 1.0,
                    stage: Stage::Rest,
                },
                white,
                NOW_NS,
            ),
        };
        let end = (self.shapes.len(), self.text.len());
        let layer = |(shapes, text): (usize, usize)| crate::panel_layers::PanelLayer {
            shapes_end: shapes as u32,
            text_end: text as u32,
            clip: None,
        };
        match split {
            Some(at) => draw_clipped_layers_with(
                device,
                gpu,
                &self.shapes,
                &self.text,
                size,
                &[layer(at), layer(end)],
                &[],
            ),
            None => draw_clipped_layers(device, gpu, &self.shapes, &self.text, size, &[layer(end)]),
        }
    }
}
