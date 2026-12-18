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
        );
    }
    shapes.len()
}

#[test]
fn hidden_parts_draw_nothing() {
    let all = view_sprites(ResultsPlacement::default());
    for part in 0..3 {
        let mut placement = ResultsPlacement::default();
        let slot = match part {
            0 => &mut placement.info,
            1 => &mut placement.stats,
            _ => &mut placement.buttons,
        };
        slot.visible = false;
        assert!(view_sprites(placement) < all, "part {part} still drawn");
    }
    let mut none = ResultsPlacement::default();
    for slot in [&mut none.info, &mut none.stats, &mut none.buttons] {
        slot.visible = false;
    }
    assert_eq!(view_sprites(none), 0);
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
