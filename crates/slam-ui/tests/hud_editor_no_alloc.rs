//! The HUD layout editor's steady state does not touch the allocator: frames and pointer
//! moves without a drag on the update side, `EditorView::push` on the draw side once the
//! texts are laid out.

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::hud_editor::{
    CATALOGUE, EditorInput, EditorLabels, EditorLayout, EditorMeasure, EditorScreen, EditorStart,
    EditorView, Source, Timeline,
};
use slam_ui::i18n::Localizer;
use slam_ui::screen::Stage;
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

#[test]
fn frames_and_pointer_moves_do_not_allocate_once_warm() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default();
    let labels = EditorLabels::from_localizer(&Localizer::builtin().unwrap());
    let mut measure = EditorMeasure::new(Arc::clone(&registry), &theme, &labels);
    let elements = CATALOGUE.iter().take(5).map(|c| c.element()).collect();
    let mut screen = EditorScreen::new(
        EditorStart {
            title: "Mine".to_owned(),
            source: Source::Own,
            kind: Default::default(),
            elements,
            game_scale: 1.0,
        },
        0,
    );
    screen.set_picture_ready(true, 0);
    screen.set_timeline(Timeline {
        at_ms: 1000.0,
        length_ms: 90_000.0,
        playing: true,
    });
    let layout = EditorLayout::new(1280.0, 720.0, &theme, &mut measure, &screen.frame());
    screen.poll(&layout, 1);
    let layout = EditorLayout::new(1280.0, 720.0, &theme, &mut measure, &screen.frame());

    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = EditorView::new(registry, theme, &labels);
    let mut shapes = ShapeBatch::with_capacity(4096);
    let mut text = SpriteBatch::with_capacity(16384);
    let mut push = |frame: &_, now| {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            frame,
            1280.0,
            720.0,
            1.0,
            Stage::Rest,
            None,
            white(),
            None,
            now,
        );
    };
    let frame = screen.frame();
    push(&frame, 0);
    push(&frame, 1);

    assert_no_alloc(|| {
        for i in 0..40u32 {
            let now = 1_000_000 * u64::from(i + 2);
            let input = EditorInput::Move {
                x: 30.0 * i as f32,
                y: 17.0 * i as f32,
            };
            std::hint::black_box(screen.input(input, &layout, now));
            std::hint::black_box(screen.poll(&layout, now));
            let frame = screen.frame();
            push(&frame, now);
        }
    });
}
