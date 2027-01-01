//! Screenshots of «Как в stable» from lazer's Legacy components (ADR-0303): the results
//! screen in a layout of the player's own made of them, the editor on it and the layouts
//! screen on the built-in one. A skin of drawn stand-ins for stable's results images over
//! the default skin gives the look. There are no references: the frames are looked at.

use std::path::Path;
use std::sync::Arc;

use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::{Device, Extent};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::hud_editor::{
    Drawn, EditorKind, EditorLabels, EditorLayout, EditorMeasure, EditorScreen, EditorStart,
    EditorView, Source,
};
use slam_ui::hud_layout::{Anchor, LayoutElement};
use slam_ui::hud_screen::{Badge, HudFrame, HudScreen, HudScreenView, LayoutRow, Picture};
use slam_ui::i18n::Localizer;
use slam_ui::menu::Rect;
use slam_ui::results::legacy::{self, Legacy, builtin_stable_section};
use slam_ui::results::picture::{Painter, Sample, StablePicture};
use slam_ui::results::stable::StableSkin;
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

/// When the frames are drawn.
const NOW_NS: u64 = 60_000_000_000;

/// An RGBA image `w` × `h` with `paint(u, v)` (0..1 each) giving each pixel.
fn image(w: u32, h: u32, paint: impl Fn(f32, f32) -> [f32; 4]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let px = paint((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            pixels.extend(px.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
        }
    }
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut writer = e.write_header().expect("PNG header");
        writer.write_image_data(&pixels).expect("PNG data");
    }
    out
}

/// A rounded box of `fill` with an `edge` border, in a picture `w` × `h`.
fn pill(w: u32, h: u32, fill: [f32; 4], edge: [f32; 4]) -> Vec<u8> {
    let r = h.min(w) as f32 * 0.25;
    image(w, h, move |u, v| {
        let (x, y) = (u * w as f32, v * h as f32);
        let dx = (r - x).max(x - (w as f32 - r)).max(0.0);
        let dy = (r - y).max(y - (h as f32 - r)).max(0.0);
        let d = (dx * dx + dy * dy).sqrt();
        if d > r {
            [0.0; 4]
        } else if d > r - 3.0 || x < 3.0 || y < 3.0 || x > w as f32 - 3.0 || y > h as f32 - 3.0 {
            edge
        } else {
            fill
        }
    })
}

/// A ring with a letter-like wedge in it, `colour`: the rank letter's stand-in.
fn letter(colour: [f32; 3]) -> Vec<u8> {
    image(369, 422, move |u, v| {
        let (x, y) = (u - 0.5, (0.5 - v) * 422.0 / 369.0);
        let r = (x * x + y * y).sqrt();
        // An A: two legs and a bar.
        let leg = (x.abs() - (0.3 - (y + 0.45) * 0.36).abs()).abs() < 0.05 && y > -0.42 && y < 0.4;
        let bar = y.abs() < 0.04 && x.abs() < 0.16;
        let a = if leg || bar {
            1.0
        } else if (0.44..0.49).contains(&r) {
            0.9
        } else {
            0.0
        };
        [colour[0], colour[1], colour[2], a]
    })
}

/// A skin folder of stand-ins for stable's results images, in `dir`.
fn write_skin(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let put = |name: &str, bytes: Vec<u8>| {
        std::fs::write(dir.join(format!("{name}.png")), bytes).map_err(|e| e.to_string())
    };
    std::fs::write(
        dir.join("skin.ini"),
        "[General]\nName: stand-in\nVersion: 2.0\n",
    )
    .map_err(|e| e.to_string())?;
    put(
        "ranking-panel",
        pill(622, 505, [0.05, 0.04, 0.12, 0.72], [0.55, 0.45, 0.95, 0.9]),
    )?;
    put(
        "ranking-title",
        image(320, 96, |u, v| {
            let stripe = ((u * 12.0 + v * 3.0).fract() < 0.5) as u8 as f32;
            [0.95, 0.55 + 0.2 * stripe, 0.25, 0.95]
        }),
    )?;
    put(
        "ranking-maxcombo",
        pill(162, 50, [0.9, 0.5, 0.25, 0.9], [1.0, 1.0, 1.0, 1.0]),
    )?;
    put(
        "ranking-accuracy",
        pill(192, 58, [0.3, 0.6, 0.95, 0.9], [1.0, 1.0, 1.0, 1.0]),
    )?;
    put(
        "ranking-perfect",
        pill(478, 150, [1.0, 0.82, 0.3, 0.95], [1.0, 1.0, 1.0, 1.0]),
    )?;
    put(
        "ranking-graph",
        image(296, 126, |u, v| {
            let grid = (u * 10.0).fract() < 0.03 || (v * 5.0).fract() < 0.05;
            if grid {
                [0.4, 0.4, 0.5, 0.8]
            } else {
                [0.08, 0.08, 0.12, 0.8]
            }
        }),
    )?;
    put(
        "ranking-retry",
        pill(330, 92, [0.85, 0.3, 0.45, 0.95], [1.0, 1.0, 1.0, 1.0]),
    )?;
    for (name, colour) in [
        ("ranking-XH", [0.85, 0.9, 1.0]),
        ("ranking-SH", [0.85, 0.9, 1.0]),
        ("ranking-X", [1.0, 0.85, 0.3]),
        ("ranking-S", [1.0, 0.85, 0.3]),
        ("ranking-A", [0.45, 0.9, 0.4]),
        ("ranking-B", [0.35, 0.6, 1.0]),
        ("ranking-C", [0.8, 0.4, 1.0]),
        ("ranking-D", [1.0, 0.35, 0.35]),
    ] {
        put(name, letter(colour))?;
    }
    Ok(())
}

/// The player's own layout of stable's components in the frames: the letter moved to the
/// left over the panel and turned, the mods under it, the graph larger and to the right,
/// Retry higher, the full combo banner hidden.
pub fn own_stable_section() -> Vec<LayoutElement> {
    let mut section = builtin_stable_section(true);
    let at = |l: Legacy| l.default_index();
    let grade = &mut section[at(Legacy::Grade)];
    grade.position = [-150.0, 250.0];
    grade.rotation = -12.0;
    grade.scale = [0.8, 0.8];
    let mods = &mut section[at(Legacy::Mods)];
    mods.anchor = Anchor::TopRight;
    mods.position = [-60.0, 380.0];
    let graph = &mut section[at(Legacy::Graph)];
    graph.position = [330.0, 330.0];
    graph.scale = [1.3, 1.3];
    let retry = &mut section[at(Legacy::Retry)];
    retry.position = [0.0, 430.0];
    section[at(Legacy::Perfect)].visible = false;
    section
}

/// Draws the frames, each `size` big: on Mesa's llvmpipe unless `any_renderer`.
pub fn render_stable_layouts(
    size: (u32, u32),
    any_renderer: bool,
) -> Result<Vec<(String, Frame)>, String> {
    let extent = Extent::new(size.0, size.1);
    let dir = std::env::temp_dir().join(format!("slam-stable-shots-{}", std::process::id()));
    write_skin(&dir)?;
    // A skin with none of stable's results images: SLAM's own panel stands in (ADR-0313).
    let bare = std::env::temp_dir().join(format!("slam-stable-bare-{}", std::process::id()));
    std::fs::create_dir_all(&bare).map_err(|e| e.to_string())?;
    std::fs::write(
        bare.join("skin.ini"),
        "[General]\nName: bare\nVersion: 2.0\n",
    )
    .map_err(|e| e.to_string())?;
    let skin_dir = dir.clone();
    let bare_dir = bare.clone();
    let result = with_headless_gl(size, move |device| {
        let driver = device.driver_info();
        if !any_renderer && !driver.contains(REFERENCE_RENDERER) {
            return Err(format!("not {REFERENCE_RENDERER}: {driver}"));
        }
        let mut gpu = Gpu::new(device)?;
        let mut frames = Vec::new();
        for language in ["ru", "en"] {
            for (name, which, skin) in [
                ("stable-layouts", Which::Screen, &dir),
                ("stable-editor", Which::Editor, &dir),
                ("stable-screen", Which::Results(false), &dir),
                ("stable-statistics", Which::Results(true), &dir),
                ("mixed-screen", Which::Mixed, &dir),
                ("bare-layouts", Which::Screen, &bare),
                ("bare-editor", Which::Editor, &bare),
            ] {
                let name = format!("{name}-{language}");
                if !super::settings::wanted(&name) {
                    continue;
                }
                match shoot(device, &mut gpu, extent, language, which, skin) {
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
    });
    let _ = std::fs::remove_dir_all(&skin_dir);
    let _ = std::fs::remove_dir_all(&bare_dir);
    result
}

#[derive(Clone, Copy)]
enum Which {
    Screen,
    Editor,
    /// Scrolled down to its details or not.
    Results(bool),
    /// lazer's panels with stable's rank and its overlay under them (ADR-0313).
    Mixed,
}

enum Drawing {
    Screen {
        view: Box<HudScreenView>,
        frame: Box<HudFrame>,
        section: Arc<[LayoutElement]>,
    },
    Editor {
        view: Box<EditorView>,
        frame: Box<slam_ui::hud_editor::EditorFrame>,
        section: Arc<[LayoutElement]>,
    },
    Results {
        view: Box<ResultsView>,
        snapshot: Box<ResultsSnapshot>,
    },
    Mixed {
        view: Box<ResultsView>,
        snapshot: Box<ResultsSnapshot>,
    },
}

struct State {
    skin: StableSkin,
    _ranking: (
        crate::ranking_skin::RankingView,
        slam_render::upload::TextureRequests,
    ),
    glyphs: GlyphCache,
    drawing: Drawing,
    picture: Box<StablePicture>,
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
    dir: &Path,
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
    let (view, ranking, requests) = super::preview::load_ranking_skin(device, gpu, dir)?;
    let mut ranking = ranking;
    ranking.loaded = true;
    ranking.choice = slam_ui::results::choice::ResultsChoice::Stable;
    let skin = view
        .resolve(&ranking)
        .ok_or("the stand-in skin did not resolve")?;
    let own: Arc<[LayoutElement]> = own_stable_section().into();
    let my_screen = match language {
        "ru" => "Мой stable".to_owned(),
        _ => "My stable".to_owned(),
    };
    let drawing = match which {
        Which::Screen => {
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
                    my_screen,
                    "results-layouts-about-own",
                    Badge::Independent,
                    false,
                ),
            ]
            .into();
            let mut screen = HudScreen::new(0);
            screen.set_rows(rows, Some(0), 0);
            screen.set_picture(Picture::Ready, 0);
            screen.set_results(true);
            Drawing::Screen {
                view: Box::new(views.hud_layouts),
                frame: Box::new(screen.frame()),
                section: builtin_stable_section(true).into(),
            }
        }
        Which::Editor => {
            let labels = EditorLabels::from_localizer(&localizer);
            let mut measure = EditorMeasure::new(Arc::clone(&registry), &theme, &labels);
            let mut screen = EditorScreen::new(
                EditorStart {
                    title: my_screen,
                    source: Source::Own,
                    elements: own.to_vec(),
                    game_scale: 1.0,
                    kind: EditorKind::Stable,
                },
                0,
            );
            screen.set_picture_ready(true, 0);
            screen.set_thumbnails(true);
            let layout = EditorLayout::new(width, height, &theme, &mut measure, &screen.frame());
            screen.poll(&layout, 1);
            // The components' boxes, as the shell gives them: on the skin's own sprites.
            let canvas = screen.document().canvas();
            let data = super::results::sample().data;
            let blocks = legacy::blocks(&skin, &data, canvas.width, canvas.height);
            for (index, size, origin) in
                legacy::drawn(&own, &blocks, skin.modern, canvas.width, canvas.height)
            {
                screen.set_drawn(index, Drawn { size, origin });
            }
            let layout = EditorLayout::new(width, height, &theme, &mut measure, &screen.frame());
            screen.poll(&layout, 2);
            Drawing::Editor {
                view: Box::new(views.hud_editor),
                frame: Box::new(screen.frame()),
                section: Arc::clone(&own),
            }
        }
        Which::Results(scrolled) => {
            let mut view = views.results;
            let sample = super::results::sample();
            let snapshot = Results::new(sample.data)
                .snapshot()
                .settled(Some(Arc::new(sample.detail)))
                .scrolled(if scrolled { 1.0 } else { 0.0 });
            view.set_section(Some(&own));
            Drawing::Results {
                view: Box::new(view),
                snapshot: Box::new(snapshot),
            }
        }
        Which::Mixed => {
            let mut view = views.results;
            let sample = super::results::sample();
            let snapshot = Results::new(sample.data)
                .snapshot()
                .settled(Some(Arc::new(sample.detail)));
            let mut section = slam_ui::results::argon::builtin_argon_section();
            // lazer's rank panel out; stable's letter and its turning overlay in its place.
            section.retain(|e| {
                slam_ui::results::parts::Part::of(&e.component)
                    != Some(slam_ui::results::parts::Part::Argon(
                        slam_ui::results::argon::ArgonPanel::Rank,
                    ))
            });
            section.extend(
                own.iter()
                    .filter(|e| {
                        matches!(
                            legacy::components(std::slice::from_ref(e)).next().flatten(),
                            Some(legacy::Legacy::Grade | legacy::Legacy::Overlay)
                        )
                    })
                    .cloned(),
            );
            let section: Arc<[LayoutElement]> = section.into();
            view.set_section(Some(&section));
            Drawing::Mixed {
                view: Box::new(view),
                snapshot: Box::new(snapshot),
            }
        }
    };
    let mut state = State {
        skin,
        _ranking: (view, requests),
        glyphs: glyph_atlas(registry, &GlyphAtlasConfig::new(device.limits()))
            .map_err(|e| e.to_string())?,
        drawing,
        picture: views.stable_picture,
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
        let (picture, sample, skin) = (&mut self.picture, &self.sample, &self.skin);
        let none = slam_ui::results::images::ImageFrames::default();
        let split = match &mut self.drawing {
            Drawing::Screen {
                view,
                frame,
                section,
            } => {
                let mut paint = |shapes: &mut ShapeBatch,
                                 text: &mut SpriteBatch,
                                 glyphs: &mut GlyphCache,
                                 rect: Rect,
                                 alpha: f32,
                                 row: Option<usize>| {
                    if row.is_none() {
                        picture.push(
                            shapes, text, glyphs, white, &rect, section, skin, sample, &none, alpha,
                        );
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
            Drawing::Editor {
                view,
                frame,
                section,
            } => {
                let mut paint = |shapes: &mut ShapeBatch,
                                 text: &mut SpriteBatch,
                                 glyphs: &mut GlyphCache,
                                 rect: Rect,
                                 alpha: f32,
                                 component: Option<usize>| {
                    use slam_ui::results::picture::{Thumbnail, thumbnail};
                    match component.map(thumbnail) {
                        Some(Some(Thumbnail::Stable(one))) => picture.push_thumbnail(
                            shapes, text, glyphs, white, &rect, one, skin, sample, alpha,
                        ),
                        Some(_) => {}
                        None => picture.push(
                            shapes, text, glyphs, white, &rect, section, skin, sample, &none, alpha,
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
            Drawing::Mixed { view, snapshot } => {
                let pose = Pose {
                    opacity: 1.0,
                    offset: 0.0,
                    scale: 1.0,
                    stage: Stage::Rest,
                };
                view.push_legacy(
                    &mut self.shapes,
                    &mut self.text,
                    &mut self.glyphs,
                    width,
                    height,
                    snapshot,
                    pose,
                    white,
                    skin,
                );
                view.push(
                    &mut self.shapes,
                    &mut self.text,
                    &mut self.glyphs,
                    width,
                    height,
                    snapshot,
                    pose,
                    white,
                    NOW_NS,
                );
                None
            }
            Drawing::Results { view, snapshot } => {
                view.push_stable(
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
                    skin,
                );
                None
            }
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
