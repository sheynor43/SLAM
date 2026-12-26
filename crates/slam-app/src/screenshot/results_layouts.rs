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

/// The player's own layout of the frames: SLAM's parts with the left column moved to the
/// right edge, the cards to the left, and the misses card turned a little.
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
            }
            _ => e.position[0] += column,
        }
    }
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
                ("layouts", Which::Screen),
                ("editor", Which::Editor),
                ("own-screen", Which::Results),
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
    Screen,
    Editor,
    Results,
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
            screen.set_rows(rows, Some(3), 3);
            screen.set_picture(Picture::Ready, 0);
            screen.set_results(true);
            Drawing::Screen {
                view: Box::new(views.hud_layouts),
                frame: Box::new(screen.frame()),
                pictures: vec![Arc::clone(&slam), Arc::clone(&slam), slam, Arc::clone(&own)],
                selected: 3,
            }
        }
        Which::Editor => {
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
                if part.part == Part::Accuracy {
                    accuracy = Some(part.map.apply([part.size[0] / 2.0, part.size[1] / 2.0]));
                }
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
        Which::Results => {
            let mut view = views.results;
            view.set_section(Some(&own));
            let sample = super::results::sample();
            let snapshot = Results::new(sample.data)
                .snapshot()
                .settled(Some(Arc::new(sample.detail)));
            Drawing::Results {
                view: Box::new(view),
                snapshot: Box::new(snapshot),
            }
        }
    };
    let mut state = State {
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
        let (picture, sample) = (&mut self.picture, &self.sample);
        let split = match &mut self.drawing {
            Drawing::Screen {
                view,
                frame,
                pictures,
                selected,
            } => {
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
                                 _: Option<usize>| {
                    picture.push(shapes, text, glyphs, white, &rect, board, sample, alpha);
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
