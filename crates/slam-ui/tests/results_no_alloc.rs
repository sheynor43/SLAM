//! The results screen's steady state does not touch the allocator: input and snapshots on
//! the update side, `ResultsView::push` on the draw side once the data's texts are laid out.

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::hud_layout::SlotPlacement;
use slam_ui::results::{
    Rank, Results, ResultsData, ResultsInput, ResultsLabels, ResultsLayout, ResultsMods,
    ResultsPlacement, ResultsStat, ResultsView, StatKind,
};
use slam_ui::screen::Pose;
use slam_ui::theme::Theme;

slam_testkit::install_counting_allocator!();

const LIMITS: Limits = Limits {
    max_texture_size: 4096,
    max_uniform_block_size: 16384,
    max_uniform_buffer_slots: 12,
    max_texture_slots: 16,
};

fn white() -> AtlasRegion {
    AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: Extent::new(1, 1),
        uv: UvRect {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
        },
    }
}

fn labels() -> ResultsLabels {
    ResultsLabels {
        score: "Score".into(),
        accuracy: "Accuracy".into(),
        max_combo: "Max combo".into(),
        mods: "Mods".into(),
        no_mods: "None".into(),
        average_hit_error: "Average hit error".into(),
        unstable_rate: "Unstable rate".into(),
        not_available: "(not available)".into(),
        stats: StatKind::ALL.map(|kind| format!("stat {}", kind.index())),
        retry: "Retry".into(),
        back: "Back".into(),
        hint: "hint".into(),
        details_title: "Details".into(),
        board: Default::default(),
        browser: Default::default(),
    }
}

fn data(id: u64) -> ResultsData {
    ResultsData {
        id,
        title: "artist - title [diff]".into(),
        score: 1_234_567,
        accuracy: 0.9876,
        rank: Rank::SH,
        stats: StatKind::ALL.map(|_| ResultsStat {
            value: 12,
            maximum: 20,
        }),
        combo: 99,
        max_combo: 120,
        mods: ResultsMods::new(["HD", "DT"]),
        average_hit_error: Some(-1.5),
        average_hit_error_text: Some("1.50 ms early".into()),
        unstable_rate: Some(90.25),
        extra: slam_ui::results::ResultsExtra {
            beatmap_by: "Beatmap by Someone".into(),
            played_by: "Played by Guest on 2026-11-20 21:55:12.".into(),
            health: (0..256)
                .map(|i| 0.5 + 0.5 * (i as f32 / 20.0).sin())
                .collect(),
            details: (0..6).map(|i| format!("Detail line {i}")).collect(),
        },
        header: Default::default(),
    }
}

#[test]
fn input_does_not_allocate() {
    let layout = ResultsLayout::new(1280.0, 720.0, &Theme::default());
    let mut screen = Results::new(data(1));
    assert_no_alloc(|| {
        for input in [
            ResultsInput::PointerMove { x: 640.0, y: 680.0 },
            ResultsInput::PointerPress { x: 640.0, y: 680.0 },
            ResultsInput::Retry,
            ResultsInput::Back,
            ResultsInput::Scroll { delta: 1.0 },
            ResultsInput::Page { delta: 1.0 },
            ResultsInput::Edge { bottom: false },
        ] {
            std::hint::black_box(screen.input(input, &layout, 5));
        }
        std::hint::black_box(screen.snapshot().scroll_at(10));
        std::hint::black_box(
            screen
                .snapshot()
                .hover_amount(slam_ui::results::ResultsButton::Back, 10),
        );
        std::hint::black_box(screen.snapshot());
    });
}

#[test]
fn view_pushes_without_allocating_once_warm() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = ResultsView::new(registry, Theme::default(), &labels());
    let mut shapes = ShapeBatch::with_capacity(256);
    let mut text = SpriteBatch::with_capacity(8192);
    let screen = Results::new(data(1));
    let snapshot = screen.snapshot();
    let pose = Pose {
        opacity: 0.5,
        offset: 0.05,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let mut frame = |snapshot: &_| {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            1280.0,
            720.0,
            snapshot,
            pose,
            white(),
            0,
        );
    };
    frame(&snapshot);
    frame(&snapshot);
    assert_no_alloc(|| {
        for _ in 0..10 {
            frame(&snapshot);
        }
    });
    assert!(shapes.len() > 8);
}

#[test]
fn stable_view_pushes_without_allocating_once_warm() {
    stable_view_without_allocating(ResultsPlacement::default());
}

#[test]
fn a_placed_stable_view_pushes_without_allocating_once_warm() {
    let moved = SlotPlacement {
        position: [12.0, -8.0],
        scale: [1.5, 0.75],
        ..SlotPlacement::default()
    };
    stable_view_without_allocating(ResultsPlacement {
        title: moved,
        rank: moved,
        info: moved,
        stats: moved,
        graph: moved,
        buttons: moved,
        ..ResultsPlacement::default()
    });
}

#[allow(clippy::field_reassign_with_default, clippy::needless_range_loop)]
fn stable_view_without_allocating(placement: ResultsPlacement) {
    use slam_render::atlas::UvRect as Uv;
    use slam_ui::results::stable::{Glyph, StableImages, StableSkin, StableSprite};

    let sprite = |w: f32, h: f32| {
        Some(StableSprite {
            texture: TextureId(3),
            uv: Uv::FULL,
            size: [w, h],
            density: 1.0,
        })
    };
    let mut images: StableImages<Option<StableSprite>> = StableImages::default();
    images.panel = sprite(622.0, 505.0);
    images.title = sprite(300.0, 75.0);
    images.perfect = sprite(478.0, 150.0);
    images.grades[1] = sprite(369.0, 422.0);
    for d in 0..10 {
        images.score_font[d] = sprite(40.0, 50.0);
        images.combo_font[d] = sprite(40.0, 50.0);
    }
    images.combo_font[Glyph::X.index()] = sprite(30.0, 50.0);
    images.mods[4] = sprite(68.0, 66.0);
    images.back = sprite(225.0, 87.0);
    images.retry = sprite(200.0, 60.0);
    images.graph = sprite(256.0, 160.0);
    let skin = StableSkin {
        modern: true,
        score_overlap: 0.0,
        combo_overlap: 0.0,
        images,
    };
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = ResultsView::new(registry, Theme::default(), &labels());
    view.set_placement(placement);
    let mut shapes = ShapeBatch::with_capacity(512);
    let mut text = SpriteBatch::with_capacity(8192);
    // Half scrolled, the pointer over Back.
    let layout = ResultsLayout::new_for(1280.0, 720.0, &Theme::default(), Some(&skin.art()))
        .placed(placement, 1280.0, 720.0);
    let mut screen = Results::new(data(1));
    screen.input(ResultsInput::Scroll { delta: 3.0 }, &layout, 0);
    let [x, y] = layout.buttons[1].centre();
    screen.input(ResultsInput::PointerMove { x, y }, &layout, 0);
    let snapshot = screen.snapshot();
    let mut now = 0;
    let mut frame = || {
        shapes.clear();
        text.clear();
        now += 7_000_000;
        view.set_time(now);
        view.push_stable(
            &mut shapes,
            &mut text,
            &mut glyphs,
            1280.0,
            720.0,
            &snapshot,
            Pose::SHOWN,
            white(),
            &skin,
        );
    };
    frame();
    frame();
    assert_no_alloc(|| {
        for _ in 0..10 {
            frame();
        }
    });
    // The panel, the letter and digits, the bar, the title and the buttons.
    assert!(shapes.len() > 20);
    // The health line and the arrows add many sprites.
    assert!(shapes.len() > 250);
}

fn view_sprites(placement: ResultsPlacement) -> usize {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = ResultsView::new(registry, Theme::default(), &labels());
    view.set_placement(placement);
    let mut shapes = ShapeBatch::with_capacity(256);
    let mut text = SpriteBatch::with_capacity(8192);
    let snapshot = Results::new(data(1)).snapshot();
    // Glyphs are not rasterised here, so only the shapes (plates, buttons) count.
    for _ in 0..2 {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            1280.0,
            720.0,
            &snapshot,
            Pose::SHOWN,
            white(),
            0,
        );
    }
    shapes.len()
}

/// The layout's `results` section moves the stable look's parts only: the screen B keeps
/// its panels (ADR-0248).
#[test]
fn the_screen_b_ignores_the_layouts_placement() {
    let all = view_sprites(ResultsPlacement::default());
    let mut none = ResultsPlacement::default();
    for slot in [&mut none.info, &mut none.stats, &mut none.buttons] {
        slot.visible = false;
    }
    assert_eq!(view_sprites(none), all);
}

#[test]
fn a_placed_view_pushes_without_allocating_once_warm() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = ResultsView::new(registry, Theme::default(), &labels());
    let mut placement = ResultsPlacement::default();
    placement.info.scale = [1.2, 1.2];
    placement.info.position = [10.0, -20.0];
    placement.buttons.alpha = 0.5;
    view.set_placement(placement);
    let mut shapes = ShapeBatch::with_capacity(256);
    let mut text = SpriteBatch::with_capacity(8192);
    let snapshot = Results::new(data(1)).snapshot();
    let mut frame = || {
        shapes.clear();
        text.clear();
        view.set_placement(placement);
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            1280.0,
            720.0,
            &snapshot,
            Pose::SHOWN,
            white(),
            0,
        );
    };
    frame();
    frame();
    assert_no_alloc(|| {
        for _ in 0..10 {
            frame();
        }
    });
}

/// A detail with every chart filled and misses with trails and frames (ADR-0248).
fn detail() -> slam_ui::results::board::ResultsDetail {
    use slam_ui::results::board::{LocalScore, Performance, ResultsDetail};
    use slam_ui::results::misses::{CursorPoint, FrameObject, MissEntry, MissKind};
    let misses = (0..7)
        .map(|i| MissEntry {
            kind: if i % 3 == 0 {
                MissKind::SliderTick
            } else {
                MissKind::Circle
            },
            object: i * 10,
            target_ms: 10_000.0 + f64::from(i) * 9_000.0,
            judgement_ms: 10_137.0 + f64::from(i) * 9_000.0,
            position: [200.0, 180.0],
            radius: 32.0,
            offset: Some(137.0),
            trajectory: (0..60)
                .map(|k| CursorPoint {
                    time: 9_700.0 + f64::from(i) * 9_000.0 + f64::from(k) * 10.0,
                    position: [100.0 + k as f32 * 3.0, 190.0],
                    held: k == 31,
                    pressed: k == 31,
                })
                .collect(),
            neighbours: vec![
                FrameObject {
                    time: 9_600.0,
                    position: [120.0, 220.0],
                    radius: 32.0,
                    number: 2,
                    spinner: false,
                },
                FrameObject {
                    time: 10_000.0 + f64::from(i) * 9_000.0,
                    position: [200.0, 180.0],
                    radius: 32.0,
                    number: 3,
                    spinner: false,
                },
            ],
        })
        .collect();
    ResultsDetail {
        hit_windows: [42.0, 90.0, 137.0],
        timings: (0..400)
            .map(|i| [5_000.0 + f64::from(i) * 250.0, f64::from(i % 41) - 20.0])
            .collect(),
        playable: [5_000.0, 105_000.0],
        average_error: Some(4.2),
        unstable_rate: Some(128.9),
        health: (0..256)
            .map(|i| 0.5 + 0.4 * (i as f32 / 9.0).sin())
            .collect(),
        miss_progress: vec![5, 14, 22, 31, 40, 48, 57],
        slider_break_progress: vec![10, 30],
        combo_breaks: 7,
        slider_breaks: 1,
        slider_ends_missed: 1,
        keys: [142, 131],
        aim_error: Some(0.21),
        spinner_rpm: Some(311.0),
        performance: Some(Performance {
            total: 19.0,
            aim: 9.8,
            speed: 5.1,
            accuracy: 3.6,
            full_combo: 27.0,
        }),
        misses,
        miss_count: 7,
        local: (0..5)
            .map(|i| LocalScore {
                rank: Rank::A,
                score: 900_000 - i * 50_000,
                accuracy: 0.95,
                mods: "HD HR".into(),
                current: i == 1,
            })
            .collect(),
        personal_best: Some((861_958, Rank::S)),
        replay_saved: true,
        ..ResultsDetail::default()
    }
}

#[test]
fn the_screen_b_and_its_miss_browser_push_without_allocating_once_warm() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = ResultsView::new(registry, Theme::default(), &labels());
    let mut shapes = ShapeBatch::with_capacity(256);
    let mut text = SpriteBatch::with_capacity(8192);
    let mut snapshot = Results::new(data(1))
        .snapshot()
        .settled(Some(Arc::new(detail())));
    snapshot.browser = Some(slam_ui::results::misses::MissBrowser::open(2, 0));
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let mut frame = |snapshot: &_, now: u64| {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            1920.0,
            1080.0,
            snapshot,
            pose,
            white(),
            now,
        );
        shapes.len()
    };
    frame(&snapshot, 1_000_000_000);
    frame(&snapshot, 1_000_000_001);
    let mut drawn = 0;
    assert_no_alloc(|| {
        for i in 0..10 {
            drawn = frame(&snapshot, 1_000_000_002 + i);
        }
    });
    assert!(drawn > 500);
    // The preview playing (ADR-0249): its time changes the text every frame, the picture
    // and then the saved cursor.
    use slam_ui::results::preview::PreviewSource;
    for source in [
        PreviewSource::Ready {
            id: 1,
            span: [-2000.0, 2000.0],
        },
        PreviewSource::Cursor {
            span: [-400.0, 400.0],
        },
    ] {
        if let Some(browser) = &mut snapshot.browser {
            browser.set_source(source, 0);
            // Zoomed and faster: the chip and the slider's number show.
            browser.zoom.zoom = 2.0;
            browser.playback.speed = 1.35;
        }
        frame(&snapshot, 2_000_000_000);
        frame(&snapshot, 2_016_000_000);
        assert_no_alloc(|| {
            for i in 0..30 {
                frame(&snapshot, 2_032_000_000 + i * 16_000_000);
            }
        });
    }
}

/// The screen B's entrance runs on the time each frame gives it: nothing else sets it.
#[test]
fn the_entrance_runs_on_the_frame_time() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = ResultsView::new(registry, Theme::default(), &labels());
    let mut shapes = ShapeBatch::with_capacity(256);
    let mut text = SpriteBatch::with_capacity(8192);
    let mut screen = Results::new(data(1));
    let start = 5_000_000_000;
    screen.start(start);
    screen.set_detail(Arc::new(detail()), start);
    let snapshot = screen.snapshot();
    let mut frame = |now: u64| {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            1920.0,
            1080.0,
            &snapshot,
            Pose::SHOWN,
            white(),
            now,
        );
        (shapes.len(), text.len())
    };
    let first = frame(start);
    let later = frame(start + 3_000_000_000);
    // The cards have come in.
    assert!(later.0 > first.0 + 100, "{first:?} -> {later:?}");
}

/// The rank's fall and everything the blow sets going (ADR-0297), at the highest rank, which
/// draws the most.
#[test]
fn the_ranks_landing_does_not_allocate() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = ResultsView::new(registry, Theme::default(), &labels());
    let mut shapes = ShapeBatch::with_capacity(4096);
    let mut text = SpriteBatch::with_capacity(8192);
    let mut screen = Results::new(ResultsData {
        rank: Rank::X,
        accuracy: 1.0,
        ..data(1)
    });
    let start = 5_000_000_000;
    screen.start(start);
    screen.set_detail(Arc::new(detail()), start);
    let snapshot = screen.snapshot();
    let (mut most, mut last) = (0, 0);
    let mut frame = |ms: u64| {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            1920.0,
            1080.0,
            &snapshot,
            Pose::SHOWN,
            white(),
            start + ms * 1_000_000,
        );
        last = shapes.len();
        most = most.max(last);
    };
    for ms in (0..4_000).step_by(20) {
        frame(ms);
    }
    assert_no_alloc(|| {
        for ms in (1_300..4_000).step_by(20) {
            frame(ms);
        }
    });
    // Against the screen at rest: little beside what the shell has room for.
    assert!(most - last < 64, "{most} shapes, {last} at rest");
}
