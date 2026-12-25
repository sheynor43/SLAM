//! The welcome window in the installer's frame does not touch the allocator once its page is
//! laid out: the hold of its button, the motion and the drawing (ADR-0284).

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::theme::Theme;
use slam_ui::welcome::{
    Action, Block, Frame, Hit, MAX_WELCOME_GLYPHS, MAX_WELCOME_SHAPES, Page, Progress, Stage,
    Welcome, WelcomeContent, WelcomeView,
};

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
fn the_installers_page_is_held_and_drawn_without_allocating() {
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let page = Page {
        step: 1,
        steps: vec!["One".into(), "Two".into()],
        frame: Frame::Installer,
        closable: true,
        action: Action::Hold,
        title: "A title".into(),
        lead: "A lead".into(),
        blocks: vec![Block::Progress(Progress {
            title: "Working".into(),
            done: 0.5,
            percent: "50%".into(),
            stages: vec![(Stage::Done, "A stage".into())],
        })],
        back: "Back".into(),
        next: "Hold to remove".into(),
        ..Page::default()
    };
    let content = Arc::new(WelcomeContent::new(&page, registry, &theme, 920.0, 580.0));
    let view = WelcomeView::new(theme);
    let mut welcome = Welcome::default();
    welcome.open(Arc::clone(&content), 0, &theme);
    let at = content.place_of(Hit::Next).unwrap();
    welcome.press(at, 1_000_000_000);
    let mut shapes = ShapeBatch::with_capacity(MAX_WELCOME_SHAPES);
    let mut text = SpriteBatch::with_capacity(MAX_WELCOME_GLYPHS);
    let mut draw = |welcome: &mut Welcome, now_ns: u64| {
        shapes.clear();
        text.clear();
        welcome.pointer(at, now_ns);
        welcome.update(now_ns);
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            &welcome.frame(now_ns, &theme),
            &content,
            None,
            None,
            None,
            &|_, _| None,
            white(),
        );
    };
    draw(&mut welcome, 1_500_000_000);
    assert_no_alloc(|| {
        for ms in [1600, 1800, 2000, 2500] {
            draw(&mut welcome, ms * 1_000_000);
        }
    });
}
