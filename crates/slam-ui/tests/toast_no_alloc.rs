//! The toast's steady state does not touch the allocator: `Toast` input on the update side
//! and `ToastView::push` with the action button on the draw side once the texts are laid out.

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::theme::Theme;
use slam_ui::toast::{Toast, ToastEntry, ToastLabels, ToastText, ToastView};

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
fn a_toast_with_a_button_pushes_and_follows_the_pointer_without_allocating() {
    let theme = Theme::default();
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let labels = ToastLabels {
        entries: vec![ToastEntry {
            title: "Skin exported".into(),
            hint: String::new(),
        }],
        action: "Show in folder".into(),
    };
    let mut view = ToastView::new(registry, theme, &labels);
    let words = ToastText {
        key: 1,
        text: Arc::from("monkvax 2026.osk · exports"),
    };
    let mut toast = Toast::new(&theme);
    toast.show_dynamic_action(0, 1_000_000);
    toast.mark_success();
    let layout = toast.layout(1280.0, 720.0, &theme);
    let button = layout.action.unwrap();
    let [bx, by] = button.centre();
    let mut shapes = ShapeBatch::with_capacity(256);
    let mut text = SpriteBatch::with_capacity(1024);
    let mut frame = |x: f32, y: f32| {
        shapes.clear();
        text.clear();
        toast.pointer(x, y, &layout, 2_000_000_000);
        toast.tick(2_000_000_000);
        view.push(
            &mut shapes,
            &mut text,
            &mut glyphs,
            &toast.frame(),
            &words,
            1280.0,
            720.0,
            2_000_000_000,
            white(),
        );
    };
    // Warm: the text is laid out for this window, the glyphs are rasterised.
    frame(0.0, 0.0);
    frame(bx, by);
    assert_no_alloc(|| {
        for i in 0..10 {
            if i % 2 == 0 {
                frame(bx, by);
            } else {
                frame(0.0, 0.0);
            }
        }
    });
}
