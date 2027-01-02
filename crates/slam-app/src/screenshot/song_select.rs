//! Screenshots of the song select (ADR-0210) with synthetic beatmaps and art, a viewing aid
//! for comparing it with `docs/design/mockups/songselect.png`. The screen is drawn by its
//! view directly, as the shell draws it, over a stand-in for the blurred, dimmed background.
//! There are no references: the frames are looked at, not compared.

use std::sync::Arc;
use std::time::{Duration, Instant};

use slam_render::atlas::AtlasRegion;
use slam_render::image::Image;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_render::upload::{
    TextureKind, TextureLoaderConfig, TextureRequests, TextureState, TextureUploads, texture_loader,
};
use slam_render::{Color, Device, Extent};
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};
use slam_ui::i18n::Localizer;
use slam_ui::menu::LogoAudio;
use slam_ui::screen::{Pose, Stage};
use slam_ui::song_select::{
    BeatmapDetails, DetailStats, DifficultyRow, LocalScores, MAX_LOCAL_SCORES, MAX_VISIBLE_ROWS,
    RowThumb, ScoreMods, ScorePlayer, ScoreRow, SearchSource, SetRow, SongFilter, SongList,
    SongSelect, SongSelectInput, SongSelectLayout, SongSelectStatus, Thumbs,
};
use slam_ui::theme::Theme;

use super::intro::{Gl, Gpu, draw_clipped_layers, settle, with_headless_gl};
use super::{Frame, LOAD_TIMEOUT, REFERENCE_RENDERER};
use crate::settings::Settings;
use crate::shell::Rows;
use crate::shell::language::interface_views;
use slam_osu::RulesProfile;

/// How many frames a shot's clock runs for, and by how much each: long enough for every ease
/// to be over.
const MOVING_FRAMES: u32 = 80;
const FRAME_NS: u64 = 50_000_000;

/// One frame's variation of the screen.
struct Variant {
    name: &'static str,
    language: &'static str,
    /// The set art covers the whole card (else it sits left of the text).
    full: bool,
    thumbs: bool,
    /// Titles too long for their cards, in the selected set too.
    long_titles: bool,
    hints: bool,
    pattern: bool,
    /// Two mods on: the Mods button's count and the pills.
    mods: bool,
    /// The menu scale; the mockups' pixels are at 1 (ADR-0237).
    ui_scale: f32,
    /// Where the screen is in a storyboard (ADR-0236): its frames next to
    /// `docs/design/mockups/storyboard-menu.png` and `storyboard-play.png`.
    stage: Stage,
    /// The filter row's state.
    shot: Shot,
    /// How many frames the clock runs for: fewer stops an animation half way.
    frames: u32,
    /// Typed into the search, then its middle selected.
    search: &'static str,
    /// The frame at which the selection moves to the next set (0: never).
    flip_at: u32,
    /// The mod select panel (ADR-0242).
    panel: Panel,
}

/// What the mod select panel shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Closed,
    /// Open: Hidden and Hard Rock on, the presets column with a skin and a missing one.
    Open,
    /// Open, with Double Time on and its settings beside its tile (ADR-0323).
    Settings,
    /// Open, with a search typed.
    Search,
    /// Open, with the save form filled in.
    Save,
    /// Open, with a preset's right-click menu.
    Menu,
    /// Open on the second page (ADR-0300), with Flashlight and Hidden on.
    SecondPage,
    /// Open on the second page with Wind Up on and its settings beside its tile (ADR-0306).
    WindUp,
    /// Open, with the settings of Difficulty Adjust (the most rows) and of Classic (the
    /// longest labels) beside their tiles.
    Adjust,
    Classic,
    /// Open, with the pointer on the first tile, and on the next one from
    /// [`Variant::flip_at`] on.
    Tip,
}

/// What the filter row shows.
#[derive(Clone, Copy)]
enum Shot {
    /// Everything at its default.
    Plain,
    /// The collection list open over the rows, a collection chosen before and the star range
    /// narrowed.
    Collections,
    /// The sort list open.
    Sort,
}

/// The default variant at `stage`, for a storyboard's frame.
const fn staged(name: &'static str, stage: Stage) -> Variant {
    Variant {
        name,
        language: "en",
        full: true,
        thumbs: true,
        long_titles: false,
        hints: false,
        pattern: true,
        mods: true,
        ui_scale: 1.0,
        stage,
        shot: Shot::Plain,
        frames: MOVING_FRAMES,
        search: "",
        flip_at: 0,
        panel: Panel::Closed,
    }
}

/// A frame `ms` into the menu → song select storyboard.
const fn entering(name: &'static str, ms: f32) -> Variant {
    staged(
        name,
        Stage::Enter {
            t: ms / slam_ui::choreography::MENU_TO_SONG_SELECT_MS,
            back: false,
        },
    )
}

const VARIANTS: [Variant; 46] = [
    // Hidden and Double Time at 1.2x: the pill shows the speed.
    Variant {
        name: "custom-mods",
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "custom-mods-ru",
        language: "ru",
        ..staged("", Stage::Rest)
    },
    // Nine mods: six signs on the plate and "+3" (ADR-0324).
    Variant {
        name: "custom-mods-many-ru-0.8",
        language: "ru",
        ui_scale: 0.8,
        ..staged("", Stage::Rest)
    },
    // Next to `docs/design/mockups/songselect.png` pixel for pixel.
    Variant {
        name: "mockup-scale",
        // One mockup pixel to one frame pixel (ADR-0237).
        ui_scale: 1.0 / slam_ui::theme::SONG_SELECT_SCALE,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "ui-0.8",
        ui_scale: 0.8,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "ru-0.8",
        language: "ru",
        ui_scale: 0.8,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "ru-1.2",
        language: "ru",
        ui_scale: 1.2,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "ui-1.2",
        ui_scale: 1.2,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "default",
        language: "en",
        full: true,
        thumbs: true,
        long_titles: false,
        hints: false,
        pattern: true,
        mods: true,
        stage: Stage::Rest,
        ui_scale: 1.0,
        shot: Shot::Plain,
        frames: MOVING_FRAMES,
        search: "",
        flip_at: 0,
        panel: Panel::Closed,
    },
    Variant {
        name: "thumbnail-left",
        language: "en",
        full: false,
        thumbs: true,
        long_titles: false,
        hints: false,
        pattern: true,
        mods: false,
        stage: Stage::Rest,
        ui_scale: 1.0,
        shot: Shot::Plain,
        frames: MOVING_FRAMES,
        search: "",
        flip_at: 0,
        panel: Panel::Closed,
    },
    Variant {
        name: "ru",
        language: "ru",
        full: true,
        thumbs: true,
        long_titles: false,
        hints: false,
        pattern: true,
        mods: false,
        stage: Stage::Rest,
        ui_scale: 1.0,
        shot: Shot::Plain,
        frames: MOVING_FRAMES,
        search: "",
        flip_at: 0,
        panel: Panel::Closed,
    },
    Variant {
        name: "long-titles",
        language: "en",
        full: true,
        thumbs: true,
        long_titles: true,
        hints: false,
        pattern: true,
        mods: false,
        stage: Stage::Rest,
        ui_scale: 1.0,
        shot: Shot::Plain,
        frames: MOVING_FRAMES,
        search: "",
        flip_at: 0,
        panel: Panel::Closed,
    },
    Variant {
        name: "hotkey-hints",
        language: "en",
        full: true,
        thumbs: true,
        long_titles: false,
        hints: true,
        pattern: true,
        mods: true,
        stage: Stage::Rest,
        ui_scale: 1.0,
        shot: Shot::Plain,
        frames: MOVING_FRAMES,
        search: "",
        flip_at: 0,
        panel: Panel::Closed,
    },
    Variant {
        name: "no-pattern-no-art",
        language: "en",
        full: true,
        thumbs: false,
        long_titles: false,
        hints: false,
        pattern: false,
        mods: false,
        stage: Stage::Rest,
        ui_scale: 1.0,
        shot: Shot::Plain,
        frames: MOVING_FRAMES,
        search: "",
        flip_at: 0,
        panel: Panel::Closed,
    },
    Variant {
        name: "filters-collections-open",
        shot: Shot::Collections,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "filters-sort-open",
        shot: Shot::Sort,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "filters-ru-collections-open",
        language: "ru",
        shot: Shot::Collections,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "filters-sort-opening",
        shot: Shot::Sort,
        frames: 3,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "filters-ru-collections-opening",
        language: "ru",
        shot: Shot::Collections,
        frames: 3,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "bright-art",
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "high-stars",
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "collapsing",
        frames: 24,
        flip_at: 20,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "search-selection",
        search: "cat loving",
        ..staged("", Stage::Rest)
    },
    // Titles and artists in the beatmaps' own script, Japanese and Chinese (ADR-0315).
    Variant {
        name: "original-language",
        flip_at: 20,
        ..staged("", Stage::Rest)
    },
    // Pinyin being composed by an input method at the search's caret (ADR-0315).
    Variant {
        name: "ime-composition",
        search: "千本",
        ..staged("", Stage::Rest)
    },
    // Next to `docs/design/mockups/mods.png`.
    Variant {
        name: "mods-panel",
        // The keys show, as on the mockup.
        hints: true,
        panel: Panel::Open,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-ru",
        // The keys show, as on the mockup.
        hints: true,
        language: "ru",
        panel: Panel::Open,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-ru-0.8",
        hints: true,
        language: "ru",
        ui_scale: 0.8,
        panel: Panel::Open,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-settings",
        // The keys show, as on the mockup.
        hints: true,
        panel: Panel::Settings,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-save",
        // The keys show, as on the mockup.
        hints: true,
        panel: Panel::Save,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-menu",
        language: "ru",
        panel: Panel::Menu,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-page2",
        hints: true,
        panel: Panel::SecondPage,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-page2-ru",
        hints: true,
        language: "ru",
        panel: Panel::SecondPage,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-wind-up-ru",
        hints: true,
        language: "ru",
        panel: Panel::WindUp,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-adjust-ru-0.8",
        language: "ru",
        ui_scale: 0.8,
        panel: Panel::Adjust,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-classic-ru",
        language: "ru",
        panel: Panel::Classic,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-panel-search",
        // The keys show, as on the mockup.
        hints: true,
        panel: Panel::Search,
        ..staged("", Stage::Rest)
    },
    // A tile's tooltip coming in, up, on its way to the next tile and there.
    Variant {
        name: "mods-tip-in",
        language: "en",
        panel: Panel::Tip,
        frames: 11,
        flip_at: 0,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-tip",
        language: "en",
        panel: Panel::Tip,
        frames: 15,
        flip_at: 0,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-tip-moving",
        language: "en",
        panel: Panel::Tip,
        frames: 17,
        flip_at: 15,
        ..staged("", Stage::Rest)
    },
    Variant {
        name: "mods-tip-moved-ru",
        language: "ru",
        panel: Panel::Tip,
        frames: 25,
        flip_at: 15,
        ..staged("", Stage::Rest)
    },
    entering("enter-300ms", 300.0),
    entering("enter-400ms", 400.0),
    entering("enter-480ms", 480.0),
    entering("enter-600ms", 600.0),
    staged(
        "leave-to-play-150ms",
        Stage::Leave {
            t: 150.0 / slam_ui::choreography::SONG_SELECT_TO_PLAY_MS,
            back: false,
        },
    ),
];

/// Draws the song select in each of its variants on a `size` window. Opens SDL video: one
/// call at a time in a process, on its main thread. `any_renderer` as in [`super::Shots`].
pub fn render_song_select(
    size: (u32, u32),
    any_renderer: bool,
) -> Result<Vec<(String, Frame)>, String> {
    render_song_select_variants(size, any_renderer, &[])
}

/// [`render_song_select`] for the variants called `names` only (all when empty): the other
/// window sizes and aspects.
pub fn render_song_select_variants(
    size: (u32, u32),
    any_renderer: bool,
    names: &[&str],
) -> Result<Vec<(String, Frame)>, String> {
    let extent = Extent::new(size.0, size.1);
    let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
    with_headless_gl(size, move |device| {
        draw_on(device, extent, any_renderer, &names)
    })
}

fn draw_on(
    device: &mut Gl,
    size: Extent,
    any_renderer: bool,
    names: &[String],
) -> Result<Vec<(String, Frame)>, String> {
    let driver = device.driver_info();
    if !any_renderer && !driver.contains(REFERENCE_RENDERER) {
        return Err(format!(
            "the references are drawn on {REFERENCE_RENDERER}, not {driver}"
        ));
    }
    let mut gpu = Gpu::new(device)?;
    let mut frames = Vec::new();
    for variant in VARIANTS
        .iter()
        .filter(|v| names.is_empty() || names.iter().any(|n| n == v.name))
    {
        match shoot(device, &mut gpu, size, variant) {
            Ok(frame) => frames.push((variant.name.to_owned(), frame)),
            Err(e) => {
                gpu.destroy(device);
                return Err(format!("{}: {e}", variant.name));
            }
        }
    }
    gpu.destroy(device);
    Ok(frames)
}

struct State {
    glyphs: GlyphCache,
    view: slam_ui::song_select::SongSelectView,
    screen: SongSelect,
    uploads: TextureUploads,
    /// One image per set, by position in the list, and the one for the background.
    art: Vec<slam_render::upload::TextureHandle>,
    backdrop: slam_render::upload::TextureHandle,
    _requests: TextureRequests,
    shapes: ShapeBatch,
    text: SpriteBatch,
    theme: Theme,
    full: bool,
    thumbs: bool,
    dim: f32,
    layout: SongSelectLayout,
    /// The clock: runs for a while so that the eases end, then stops.
    now_ns: u64,
    moved: u32,
    frames: u32,
    flip_at: u32,
    stage: Stage,
    /// An input method's composition over the search (ADR-0315).
    composition: Option<(
        slam_ui::widgets::composition::CompositionView,
        slam_ui::widgets::composition::Composition,
    )>,
}

fn shoot(device: &mut Gl, gpu: &mut Gpu, size: Extent, variant: &Variant) -> Result<Frame, String> {
    let mut settings = Settings::default();
    settings.song_select.thumbnails = crate::settings::Thumbnails::default();
    let theme = Theme {
        song_difficulty_info: slam_ui::song_select::DifficultyInfo::StarsAndPp,
        ..Theme::default()
    }
    .with_hotkey_hints(variant.hints)
    .with_ui_scale(variant.ui_scale);
    let theme = Theme {
        pattern_card: if variant.pattern {
            theme.pattern_card
        } else {
            0.0
        },
        ..theme
    };
    let registry = Arc::new(FontRegistry::with_builtin());
    let localizer = Localizer::builtin().map_err(|e| e.to_string())?;
    localizer
        .set_language(variant.language)
        .map_err(|e| e.to_string())?;
    let rows = Rows::new(&settings);
    let views = interface_views(&registry, theme, &localizer, &rows, &settings);
    let (width, height) = (size.width as f32, size.height as f32);
    let layout = SongSelectLayout::new(width, height, &theme)
        .with_mod_columns(&crate::shell::mod_columns(RulesProfile::Lazer));
    let original = matches!(variant.name, "original-language" | "ime-composition");
    let mut screen = sample_screen(
        variant.long_titles,
        variant.name == "high-stars",
        original,
        &layout,
    );
    show_filters(&mut screen, variant.shot, &layout);
    // The update thread's layout as the shell fits it: the boxes to their texts, the chips'
    // rows and the open plate's height (ADR-0237).
    let mut layout = layout;
    layout
        .filters
        .fit(slam_ui::song_select::measure_filter_boxes(
            Arc::clone(&registry),
            &theme,
            &crate::shell::language::filter_labels(&localizer),
            &layout,
            &screen.filter_state(),
        ));
    let rows = slam_ui::song_select::measure_chip_rows(
        Arc::clone(&registry),
        &theme,
        &crate::shell::language::detail_labels(&localizer),
        &layout,
        screen.detail_stats().as_ref(),
    );
    let layout = layout.with_chip_rows(rows, &theme);
    if !variant.search.is_empty() {
        screen.type_text(variant.search, &layout);
        // Measured as the update thread does, so that the caret stands after the text.
        slam_ui::song_select::SearchMeasure::new(Arc::clone(&registry), &theme).sync(
            &mut screen,
            &layout,
            &theme,
        );
    }
    // The composition goes on after the text typed; elsewhere the middle is selected.
    if !variant.search.is_empty() && variant.name != "ime-composition" {
        use slam_ui::song_select::SongSelectInput as I;
        use slam_ui::widgets::EditKey;
        screen.input(
            I::Edit(EditKey::Place {
                at: 1,
                extend: false,
            }),
            &layout,
        );
        screen.input(
            I::Edit(EditKey::Place {
                at: 4,
                extend: true,
            }),
            &layout,
        );
    }
    if variant.mods {
        // HD and HR.
        *screen.mods_mut() =
            slam_ui::song_select::ModSelect::new(crate::shell::mod_columns(RulesProfile::Lazer));
        screen.mods_mut().set_active(1, 0, true);
        screen.mods_mut().set_active(1, 1, true);
        if variant.name.starts_with("custom-mods") {
            // Hidden and Double Time at 1.2x, by their tiles in the lazer columns.
            let columns = crate::shell::mod_columns(RulesProfile::Lazer);
            let tile = |acronym: &str| {
                columns
                    .iter()
                    .enumerate()
                    .find_map(|(c, tiles)| Some((c, tiles.iter().position(|a| *a == acronym)?)))
                    .unwrap()
            };
            let mods = screen.mods_mut();
            mods.set_active(1, 0, false);
            mods.set_active(1, 1, false);
            let many: &[&str] = if variant.name.contains("many") {
                &["NF", "HR", "FL", "CL", "WG", "AC", "BL"]
            } else {
                &[]
            };
            mods.set_total_multiplier(1.28);
            for &acronym in ["HD", "DT"].iter().chain(many) {
                let (column, index) = tile(acronym);
                mods.set_active(column, index, true);
            }
            let (column, index) = tile("DT");
            mods.set_detail(
                column,
                index,
                slam_ui::song_select::mod_select::TileDetail::Speed(120),
            );
        }
    }
    let layout = if variant.panel == Panel::Closed {
        layout
    } else {
        open_mod_panel(
            &mut screen,
            layout,
            variant.panel,
            &registry,
            &theme,
            &localizer,
            &settings,
        )
    };
    // The logo's beat and a beat for the selection's glow.
    screen.set_beat(Some(0.35));
    let audio = LogoAudio {
        track_ms: None,
        timing: None,
        spectrum: None,
    };
    screen.tick_logo(0, &audio, theme.effects);
    screen.tick(0, &layout);
    let config = TextureLoaderConfig {
        max_textures: 64,
        ..TextureLoaderConfig::new(device.limits())
    };
    let (mut requests, uploads) = texture_loader(&config).map_err(|e| e.to_string())?;
    let list = screen.snapshot().list;
    let mut art = Vec::new();
    for (i, _) in list.sets.iter().enumerate() {
        let handle = requests
            .load_pixels(
                art_image(i as u32, 320, 180, variant.name == "bright-art"),
                TextureKind::Standalone,
            )
            .map_err(|e| format!("{:?}", e.reason))?;
        art.push(handle);
    }
    let backdrop = requests
        .load_pixels(art_image(4, 480, 270, false), TextureKind::Standalone)
        .map_err(|e| format!("{:?}", e.reason))?;
    let composition = (variant.name == "ime-composition").then(|| {
        let mut composition = slam_ui::widgets::composition::Composition::default();
        composition.take("ying'hua", true, true, 8);
        (
            slam_ui::widgets::composition::CompositionView::new(Arc::clone(&registry), theme),
            composition,
        )
    });
    let mut state = State {
        composition,
        glyphs: glyph_atlas(registry, &GlyphAtlasConfig::new(device.limits()))
            .map_err(|e| e.to_string())?,
        view: views.song_select,
        screen,
        uploads,
        art,
        backdrop,
        _requests: requests,
        shapes: ShapeBatch::with_capacity(512),
        text: SpriteBatch::with_capacity(8192),
        theme,
        full: variant.full,
        thumbs: variant.thumbs,
        dim: settings.song_select.background_dim as f32,
        layout,
        now_ns: 0,
        moved: 0,
        frames: variant.frames,
        flip_at: variant.flip_at,
        stage: variant.stage,
    };
    let deadline = Instant::now() + LOAD_TIMEOUT;
    while !state.ready() {
        state.uploads.process(device, &mut gpu.textures);
        if Instant::now() > deadline {
            return Err("the art did not load".to_owned());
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
    fn ready(&self) -> bool {
        self.art
            .iter()
            .chain([&self.backdrop])
            .all(|h| matches!(self.uploads.get(*h), TextureState::Ready(_)))
    }

    fn region(&self, handle: slam_render::upload::TextureHandle) -> Option<AtlasRegion> {
        match self.uploads.get(handle) {
            TextureState::Ready(region) => Some(region),
            _ => None,
        }
    }

    fn draw(&mut self, device: &mut Gl, gpu: &mut Gpu, size: Extent) -> Result<(), String> {
        let (width, height) = (size.width as f32, size.height as f32);
        self.uploads.process(device, &mut gpu.textures);
        if self.moved < self.frames {
            self.moved += 1;
            self.now_ns += FRAME_NS;
            if self.flip_at != 0 && self.moved == self.flip_at {
                let input = match self.screen.mods().is_open() {
                    true => tile_hover(&self.screen, &self.layout, 1),
                    false => slam_ui::song_select::SongSelectInput::Right,
                };
                self.screen.input(input, &self.layout);
            }
            self.screen.tick(self.now_ns, &self.layout);
            let audio = LogoAudio {
                track_ms: None,
                timing: None,
                spectrum: None,
            };
            self.screen
                .tick_logo(self.now_ns, &audio, self.theme.effects);
        }
        let now_ns = self.now_ns;
        self.shapes.clear();
        self.text.clear();
        // The background: the art over the window, dimmed.
        if let Some(region) = self.region(self.backdrop) {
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
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: self.dim,
                },
            ));
        }
        let snapshot = self.screen.snapshot();
        let mut rows: [Option<RowThumb>; MAX_VISIBLE_ROWS] = [None; MAX_VISIBLE_ROWS];
        for (slot, row) in rows.iter_mut().zip(snapshot.rows()) {
            let set = match *row {
                slam_ui::song_select::Row::Set(set) => set,
                slam_ui::song_select::Row::Difficulty { .. } => continue,
            };
            let handle = self.art[set % self.art.len()];
            if let Some(region) = self.region(handle) {
                *slot = Some(RowThumb { handle, region });
            }
        }
        let split = self.view.push(
            &mut self.shapes,
            &mut self.text,
            &mut self.glyphs,
            width,
            height,
            &snapshot,
            Pose {
                stage: self.stage,
                ..Pose::SHOWN
            },
            gpu.white,
            Thumbs {
                enabled: self.thumbs,
                full: self.full,
                rows: &rows,
                now_ns,
                logo: gpu.logo.as_ref(),
            },
        );
        if let Some((view, composition)) = &mut self.composition {
            let frame = slam_ui::widgets::composition::CompositionFrame {
                composition: *composition,
                caret: self.screen.text_caret(&self.layout, &self.theme),
            };
            view.push(
                &mut self.shapes,
                &mut self.text,
                &mut self.glyphs,
                &frame,
                width,
                height,
                gpu.white,
            );
        }
        // As the game's frame: the logo over the list, the mod panel over both, a preset's
        // menu over the panel.
        let mut layers: Vec<crate::panel_layers::PanelLayer> =
            [split.logo, split.panel, split.popup]
                .into_iter()
                .flatten()
                .map(|(shapes_end, text_end)| crate::panel_layers::PanelLayer {
                    shapes_end,
                    text_end,
                    clip: None,
                })
                .collect();
        layers.push(crate::panel_layers::PanelLayer {
            shapes_end: self.shapes.len() as u32,
            text_end: self.text.len() as u32,
            clip: None,
        });
        draw_clipped_layers(device, gpu, &self.shapes, &self.text, size, &layers)
    }
}

/// A picture of soft coloured blobs on a dark ground, different for each `seed`: stands in
/// for a beatmap's background.
/// `bright`: near white instead, to show any rim a card's edge would leak.
fn art_image(seed: u32, width: u32, height: u32, bright: bool) -> Image {
    const HUES: [[f32; 3]; 8] = [
        [0.85, 0.2, 0.35],
        [0.25, 0.45, 0.9],
        [0.95, 0.6, 0.2],
        [0.4, 0.8, 0.5],
        [0.8, 0.3, 0.7],
        [0.3, 0.75, 0.85],
        [0.9, 0.85, 0.3],
        [0.55, 0.4, 0.85],
    ];
    let a = HUES[seed as usize % HUES.len()];
    let b = HUES[(seed as usize * 3 + 1) % HUES.len()];
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
            let phase = seed as f32 * 1.7;
            let blob = |cx: f32, cy: f32, r: f32| {
                let d = ((u - cx).powi(2) + (v - cy).powi(2)).sqrt();
                (1.0 - d / r).clamp(0.0, 1.0)
            };
            let w1 = blob(0.65 + 0.15 * phase.sin(), 0.45, 0.45);
            let w2 = blob(0.25, 0.7 + 0.1 * phase.cos(), 0.35);
            let stripe = (((u * 9.0 + v * 4.0 + phase).sin() + 1.0) * 0.5) * 0.12;
            for c in 0..3 {
                if bright {
                    pixels.push((250.0 - stripe * 80.0) as u8);
                    continue;
                }
                let value = 0.1 + a[c] * w1 * 0.9 + b[c] * w2 * 0.7 + stripe;
                pixels.push((value.clamp(0.0, 1.0) * 255.0) as u8);
            }
            pixels.push(255);
        }
    }
    Image {
        size: Extent::new(width, height),
        pixels,
    }
}

/// A list of synthetic sets with the fourth selected and the details of its first
/// difficulty.
/// `high_stars`: the selected set's difficulties are all rated 7.9 and up, in the dark end of
/// the star colours.
/// Opens the mod select panel on `screen` as the shell dresses it: the tiles measured, keys,
/// settings and what rules a tile out, the presets and the effect on the selected beatmap.
/// Returns the layout fitted to the measured tiles.
fn open_mod_panel(
    screen: &mut SongSelect,
    mut layout: SongSelectLayout,
    panel: Panel,
    registry: &Arc<FontRegistry>,
    theme: &Theme,
    localizer: &Localizer,
    settings: &Settings,
) -> SongSelectLayout {
    use crate::shell::mod_panel::sync_tiles;
    use slam_osu::mods::{ModSet, SliderBounds};
    use slam_ui::song_select::{ModEffect, ModSelect, PresetEntry};
    let labels = crate::shell::language::song_select_labels(localizer, settings);
    let measure = slam_ui::song_select::measure_mod_select(
        Arc::clone(registry),
        theme,
        &labels,
        &layout.mods,
    );
    layout.mods.fit(&measure);
    let columns = crate::shell::mod_columns(RulesProfile::Lazer);
    let templates = crate::shell::mod_templates(RulesProfile::Lazer);
    *screen.mods_mut() = ModSelect::new(columns);
    let mods = screen.mods_mut();
    mods.set_theme(theme);
    mods.set_names(
        labels
            .mod_texts
            .iter()
            .map(|column| column.iter().map(|texts| texts.name.clone()).collect())
            .collect(),
    );
    let on: &[&str] = match panel {
        Panel::Settings => &["HD", "DT"],
        Panel::SecondPage => &["HD", "FL"],
        Panel::WindUp => &["HD", "WU"],
        Panel::Adjust => &["HD", "DA"],
        Panel::Classic => &["HD", "CL"],
        _ => &["HD", "HR"],
    };
    let selected = ModSet::new(on.iter().map(|a| slam_osu::Mod::from_acronym(a)).collect())
        .expect("the shot's mods go together");
    sync_tiles(
        mods,
        &templates,
        &selected,
        crate::settings::model::ModHotkeyStyle::Sequential,
    );
    let difficulty = crate::multipliers::NEUTRAL_DIFFICULTY;
    for (c, acronyms) in columns.iter().enumerate() {
        for (i, acronym) in acronyms.iter().enumerate() {
            mods.set_active(c, i, on.contains(acronym));
            let shown = selected
                .get(acronym)
                .unwrap_or_else(|| crate::multipliers::default_mod(acronym));
            mods.set_multiplier(c, i, crate::multipliers::mod_multiplier(shown, &difficulty));
        }
    }
    mods.set_total_multiplier(crate::multipliers::set_multiplier(&selected, &difficulty));
    let hard_rock = on.contains(&"HR");
    mods.set_effect(ModEffect {
        shown: true,
        stars: [5.42, if hard_rock { 5.87 } else { 7.31 }],
        approach_rate: [9.0, if hard_rock { 10.0 } else { 10.33 }],
        overall_difficulty: [8.0, if hard_rock { 10.0 } else { 9.78 }],
        circle_size: [4.0, if hard_rock { 5.2 } else { 4.0 }],
        drain_rate: [5.0, if hard_rock { 7.0 } else { 5.0 }],
        bpm: [180.0, if hard_rock { 180.0 } else { 270.0 }],
        length_ms: [212_000.0, if hard_rock { 212_000.0 } else { 141_333.0 }],
    });
    let preset = |name: &str, mods: &str, skin: Option<&str>, missing: bool| PresetEntry {
        name: name.to_owned(),
        mods: mods.to_owned(),
        skin: skin.map(str::to_owned),
        skin_missing: missing,
    };
    screen.set_mod_presets(Arc::from([
        preset("Farm", "HD DT", Some("Rafis"), false),
        preset("Hard", "HD HR", None, false),
        preset("Old tourney", "HD HR", Some("WhiteCat 2.1"), true),
        preset("", "EZ HD", None, false),
    ]));
    screen.set_current_preset((panel != Panel::Settings).then_some(1));
    screen.set_skin_in_use(Some(Arc::from("Rafis")));
    screen.input(SongSelectInput::ToggleMods, &layout);
    match panel {
        Panel::Settings | Panel::WindUp | Panel::Adjust | Panel::Classic => {
            let acronym = match panel {
                Panel::WindUp => "WU",
                Panel::Adjust => "DA",
                Panel::Classic => "CL",
                _ => "DT",
            };
            if panel == Panel::WindUp {
                screen.input(SongSelectInput::PageDown, &layout);
            }
            let mut rows = crate::shell::mod_settings::SettingRows::default();
            rows.build(&selected, Some(acronym), &SliderBounds::default(), None);
            let (column, index) = columns
                .iter()
                .enumerate()
                .find_map(|(c, a)| a.iter().position(|m| *m == acronym).map(|i| (c, i)))
                .expect("the mod has a tile");
            let mods = screen.mods_mut();
            mods.set_setting_rows(rows.rows());
            mods.open_settings(column, index);
        }
        Panel::Search => {
            screen.input(SongSelectInput::Find, &layout);
            screen.type_text("time", &layout);
        }
        Panel::SecondPage => {
            screen.input(SongSelectInput::PageDown, &layout);
        }
        Panel::Save => {
            let flow = *screen.mods().flow();
            let row = layout
                .mods
                .arranged(&flow)
                .preset_rect(flow.presets, &flow)
                .expect("the save row is shown");
            let [x, y] = row.centre();
            screen.input(SongSelectInput::PointerPress { x, y }, &layout);
            screen.type_text("Farm 2", &layout);
            screen.input(SongSelectInput::Right, &layout);
            // The pointer away from the form, so that nothing shows hovered.
            screen.input(SongSelectInput::PointerMove { x: 0.0, y: 0.0 }, &layout);
        }
        Panel::Menu => {
            let flow = *screen.mods().flow();
            let row = layout
                .mods
                .arranged(&flow)
                .preset_rect(0, &flow)
                .expect("the first preset is shown");
            let [x, y] = row.centre();
            screen.input(SongSelectInput::SecondaryPress { x, y }, &layout);
            let menu = screen.mods().snapshot().menu.expect("the menu is open");
            let edit = layout
                .mods
                .arranged(&flow)
                .menu_row(menu.at, slam_ui::song_select::MenuItem::Edit);
            let [x, y] = edit.centre();
            screen.input(SongSelectInput::PointerMove { x, y }, &layout);
        }
        Panel::Tip => {
            let over = tile_hover(screen, &layout, 0);
            screen.input(over, &layout);
        }
        Panel::Open | Panel::Closed => {}
    }
    layout
}

/// The pointer on tile `index` of the mod panel's first column.
fn tile_hover(screen: &SongSelect, layout: &SongSelectLayout, index: usize) -> SongSelectInput {
    let flow = *screen.mods().flow();
    let tile = layout
        .mods
        .arranged(&flow)
        .tile_rect(0, index, &flow)
        .expect("the first column has the tile");
    let [x, y] = tile.centre();
    SongSelectInput::PointerMove { x, y }
}

/// Sets shown in their own script with the original-language setting (ADR-0315): the index
/// in the sample list, the romanised artist and title, and the original ones.
const ORIGINAL: [(usize, &str, &str, &str, &str); 4] = [
    (
        3,
        "Zhou Shen",
        "Da Yu",
        "\u{5468}\u{6df1}",
        "\u{5927}\u{9c7c}",
    ),
    (
        4,
        "Kurousa-P feat. Hatsune Miku",
        "Senbonzakura",
        "\u{9ed2}\u{3046}\u{3055}P feat. \u{521d}\u{97f3}\u{30df}\u{30af}",
        "\u{5343}\u{672c}\u{685c}",
    ),
    (
        5,
        "Yorushika",
        "Itte.",
        "\u{30e8}\u{30eb}\u{30b7}\u{30ab}",
        "\u{8a00}\u{3063}\u{3066}\u{3002}",
    ),
    (8, "Kano", "Stella-rium", "\u{9e7f}\u{4e43}", "Stella-rium"),
];

fn sample_screen(
    long_titles: bool,
    high_stars: bool,
    original: bool,
    layout: &SongSelectLayout,
) -> SongSelect {
    type Sample = (
        &'static str,
        &'static str,
        &'static str,
        &'static [(&'static str, f32)],
        [u8; 2],
    );
    const SETS: [Sample; 9] = [
        (
            "A*Teens",
            "Gimme! Gimme! Gimme! (Nightcore Mix)",
            "Piscis",
            &[
                ("Easy", 1.9),
                ("Normal", 2.8),
                ("Hard", 4.0),
                ("Insane", 5.2),
            ],
            *b"\0\0",
        ),
        (
            "A*Teens",
            "Gimme! Gimme! Gimme! (Nightcore Mix)",
            "ShadowSoul",
            &[("Easy", 1.9), ("Normal", 3.4), ("Hard", 4.4)],
            *b"A\0",
        ),
        (
            "aespa",
            "ATTITUDE (TV Size)",
            "Yumerios",
            &[
                ("Easy", 1.5),
                ("Normal", 2.5),
                ("Hard", 4.1),
                ("Insane", 5.0),
                ("Expert", 6.4),
            ],
            *b"\0\0",
        ),
        (
            "AKASAKI",
            "Bunny Girl",
            "Ducky-",
            &[("Easy", 1.7), ("Normal", 3.1), ("Hard", 4.9)],
            *b"S\0",
        ),
        (
            "Akina",
            "Cat Loving",
            "Amia",
            &[
                ("Normal", 2.42),
                ("Hard", 3.61),
                ("I'm the Only One That Can Endure Your Love", 5.07),
            ],
            *b"S\0",
        ),
        (
            "ALiCE'S EMOTiON",
            "Dark Flight Dreamer",
            "Sakaue Nachi",
            &[
                ("Easy", 1.6),
                ("Normal", 2.6),
                ("Hard", 3.9),
                ("Insane", 5.1),
                ("Expert", 6.2),
            ],
            *b"\0\0",
        ),
        (
            "Alvaro Soler",
            "El Mismo Sol (Cut Ver.)",
            "Mita",
            &[
                ("Easy", 1.8),
                ("Normal", 2.7),
                ("Hard", 3.8),
                ("Insane", 4.9),
                ("Another", 5.9),
                ("Extra", 6.7),
            ],
            *b"B\0",
        ),
        (
            "Camellia",
            "Exit This Earth's Atomosphere",
            "Realazy",
            &[("Easy", 1.6), ("Hard", 4.1), ("Extra", 7.9)],
            *b"\0\0",
        ),
        (
            "Kano",
            "Stella-rium",
            "Nathan",
            &[("Easy", 1.7), ("Normal", 2.9)],
            *b"\0\0",
        ),
    ];
    let sets = SETS
        .iter()
        .enumerate()
        .map(|(i, &(artist, title, creator, difficulties, rank))| {
            let (artist, title, creator): (String, String, String) = if long_titles && i != 3 {
                (
                    format!("{artist} feat. Some Very Long Collaboration Name"),
                    format!("{title} -Extended Remix of the Original Song- (TV Size)"),
                    format!("{creator} and many many guest mappers"),
                )
            } else {
                (artist.into(), title.into(), creator.into())
            };
            // As the library publishes them: the original shown, the romanised kept for the
            // order (ADR-0315).
            let (artist, title, artist_romanised, title_romanised) =
                match ORIGINAL.iter().find(|o| original && o.0 == i) {
                    Some(&(_, artist, title, artist_unicode, title_unicode)) => (
                        artist_unicode.to_owned(),
                        title_unicode.to_owned(),
                        artist.to_owned(),
                        title.to_owned(),
                    ),
                    None => (artist, title, String::new(), String::new()),
                };
            SetRow {
                key: i as u64 + 1,
                artist: artist.clone(),
                title: title.clone(),
                creator: creator.clone(),
                artist_romanised,
                title_romanised,
                best_rank: rank,
                difficulties: difficulties
                    .iter()
                    .enumerate()
                    .map(|(d, &(version, stars))| {
                        let version = if long_titles && i == 4 && d == 2 {
                            "I'm the Only One That Can Endure Your Love Even When Everything Breaks"
                        } else {
                            version
                        };
                        let mut row = DifficultyRow::new(SearchSource {
                            difficulty: version,
                            creator: &creator,
                            artist: &artist,
                            title: &title,
                            ..SearchSource::default()
                        });
                        row.key = (i * 10 + d) as u64 + 1;
                        let stars = if high_stars && i == 4 {
                            [8.4, 12.4, 7.9][d]
                        } else {
                            stars
                        };
                        row.stars = Some(stars);
                        row.pp = Some((stars * stars * 5.0).round());
                        row.circle_size = 3.4;
                        row.approach_rate = 5.5;
                        row.overall_difficulty = 4.5;
                        row.drain_rate = 4.0;
                        row
                    })
                    .collect(),
            }
        })
        .collect();
    let list = Arc::new(SongList { sets });
    let filter = SongFilter::for_list(&list);
    let mut screen = SongSelect::new();
    screen.set_list(list, filter);
    screen.set_status(SongSelectStatus::Ready);
    // The fifth set.
    for input in [SongSelectInput::Right; 4] {
        screen.input(input, layout);
    }
    screen.set_details(Some(sample_details()));
    screen
}

/// Puts the filter row into the state of `shot`: collections to choose from, and the lists
/// opened by the pointer as the player would.
fn show_filters(screen: &mut SongSelect, shot: Shot, layout: &SongSelectLayout) {
    use slam_ui::song_select::{CollectionSet, FilterChoice};
    if matches!(shot, Shot::Plain) {
        return;
    }
    let collections: Arc<[CollectionSet]> = Arc::from(vec![
        CollectionSet {
            name: "Favourites".into(),
            keys: (1..40).collect(),
        },
        CollectionSet {
            name: "Farm maps with a name too long for the list to hold in one line".into(),
            keys: (40..60).collect(),
        },
        CollectionSet {
            name: "Streams".into(),
            keys: vec![],
        },
        CollectionSet {
            name: "Old".into(),
            keys: vec![],
        },
    ]);
    screen.set_collections(collections);
    let center = |r: slam_ui::menu::Rect| (r.x + r.width / 2.0, r.y + r.height / 2.0);
    if matches!(shot, Shot::Collections) {
        screen.set_filter_choice(&FilterChoice {
            collection: "Favourites".into(),
            star_min: 1.5,
            star_max: 5.0,
            ..FilterChoice::default()
        });
        let (x, y) = center(layout.filters.collection);
        screen.input(SongSelectInput::PointerPress { x, y }, layout);
        screen.input(SongSelectInput::PointerRelease, layout);
        // The pointer on the second option.
        let list = layout
            .filters
            .dropdown(slam_ui::song_select::Menu::Collection, 5, 0);
        let (x, y) = center(list.option(1));
        screen.input(SongSelectInput::PointerMove { x, y }, layout);
    } else {
        let (x, y) = center(layout.filters.sort);
        screen.input(SongSelectInput::PointerPress { x, y }, layout);
        screen.input(SongSelectInput::PointerRelease, layout);
    }
}

fn sample_details() -> BeatmapDetails {
    let score = |name: &str, total_score, accuracy, combo, rank: &[u8; 2], mods: &[&str], day| {
        Some(ScoreRow {
            total_score,
            accuracy,
            max_combo: combo,
            rank: *rank,
            mods: ScoreMods::from_acronyms(mods.iter().copied()),
            multiplier: 1.0,
            date_ms: 1_794_000_000_000 + i64::from(day) * 86_400_000,
            player: ScorePlayer::new(name),
            ..Default::default()
        })
    };
    let mut rows = [None; MAX_LOCAL_SCORES];
    rows[0] = score("sheynor43", 861_958, 0.9514, 432, b"S\0", &[], 0);
    rows[1] = score("sheynor43", 702_114, 0.9280, 310, b"A\0", &["HD"], 2);
    rows[2] = score("sheynor43", 415_377, 0.8702, 155, b"B\0", &["DT"], 4);
    BeatmapDetails {
        circle_size: 3.4,
        approach_rate: 5.5,
        overall_difficulty: 4.5,
        drain_rate: 4.0,
        stats: Some(DetailStats {
            length_ms: 113_000,
            bpm_minimum: 163,
            bpm_maximum: 163,
            bpm_most_common: 163,
            circles: 135,
            sliders: 145,
            spinners: 0,
        }),
        scores: Some(LocalScores {
            rows,
            extra: std::array::from_fn(|i| {
                let (pp, unstable_rate, rate) =
                    [(312.0, 98.2, 1.0), (244.0, 128.4, 1.0), (188.0, 141.0, 1.5)]
                        .get(i)
                        .copied()
                        .unwrap_or((0.0, 0.0, 1.0));
                slam_ui::song_select::ScoreExtra {
                    local: Some((20_780 + 2 * i as i64, 14 * 60 + 5)),
                    pp: (i < 3).then_some(pp),
                    unstable_rate: (i < 3).then_some(unstable_rate),
                    rate: (i < 3).then_some(rate),
                    replay: i == 1,
                }
            }),
        }),
    }
}
