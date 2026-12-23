//! The intro does not touch the allocator once warm: its state on the update side and
//! `IntroView::push` on the draw side (ADR-0114, ADR-0256).

use std::sync::Arc;

use slam_render::Extent;
use slam_render::Origin;
use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::hal::Limits;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::intro::{Intro, IntroFrame, IntroKind, IntroView, LENGTH_NS};
use slam_ui::menu::LogoArt;
use slam_ui::theme::Theme;

slam_testkit::install_counting_allocator!();

const FRAME_NS: u64 = 16_000_000;

#[test]
fn intro_state_does_not_allocate() {
    let mut intro = Intro::new(IntroKind::Rifts);
    assert_no_alloc(|| {
        intro.start(0);
        let mut now = 0;
        while now < LENGTH_NS + FRAME_NS {
            std::hint::black_box(intro.snapshot(now));
            std::hint::black_box(intro.music_due(now));
            now += FRAME_NS;
        }
        intro.skip(now);
    });
}

#[test]
fn view_pushes_without_allocating_once_warm() {
    const LIMITS: Limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let view = IntroView::new(&registry, Theme::default());
    let white = AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: Extent::new(1, 1),
        uv: UvRect {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
        },
    };
    let art = LogoArt::all(white);
    let mut shapes = ShapeBatch::with_capacity(16);
    let mut text = SpriteBatch::with_capacity(16);
    let mut intro = Intro::new(IntroKind::Rifts);
    intro.start(0);
    let mut most = 0;
    let mut play = || {
        let mut now = 0;
        while let Some(snapshot) = intro.snapshot(now) {
            shapes.clear();
            text.clear();
            view.push(
                &mut shapes,
                &mut text,
                &mut glyphs,
                &snapshot,
                &IntroFrame {
                    width: 1280.0,
                    height: 720.0,
                    white,
                    art: Some(&art),
                    logo: None,
                    over_desktop: true,
                },
            );
            most = most.max(shapes.len());
            now += FRAME_NS;
        }
    };
    // Warm: the first run grows the batches and asks for the glyphs.
    play();
    assert_no_alloc(play);
    // The rifts, their glow and the sparks of a cut; the shell's batch must hold them.
    assert!(most > 200, "{most}");
    println!("at most {most} quads");
}
