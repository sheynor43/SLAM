//! The skin preview strip's frame does not touch the allocator.

use slam_app::skin_preview::{MAX_PREVIEW_SHAPES, PreviewSkin, Ready, Resolved, draw};
use slam_render::atlas::UvRect;
use slam_render::shape::ShapeBatch;
use slam_render::textures::TextureId;
use slam_testkit::assert_no_alloc;
use slam_ui::menu::Rect;
use slam_ui::settings_screen::StripPlacement;

slam_testkit::install_counting_allocator!();

#[test]
fn the_strip_frame_does_not_allocate() {
    let image = |side: f32| {
        Some(Ready {
            texture: TextureId(2),
            uv: UvRect::FULL,
            size: [side, side],
        })
    };
    let images = Resolved {
        circle: image(128.0),
        overlay: image(128.0),
        approach: image(128.0),
        digits: [image(40.0), image(40.0)],
        judgements: [image(90.0); 4],
        cursor: image(64.0),
        middle: image(16.0),
        trail: image(64.0),
    };
    let skin = PreviewSkin {
        loaded: true,
        combo: [[1.0, 0.5, 0.0, 1.0], [0.0, 0.5, 1.0, 1.0]],
        ..PreviewSkin::default()
    };
    let strip = StripPlacement {
        row: 0,
        rect: Rect {
            x: 100.0,
            y: 200.0,
            width: 468.0,
            height: 132.0,
        },
        content: Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        },
        opacity: 0.8,
        hovered: false,
    };
    let mut shapes = ShapeBatch::with_capacity(MAX_PREVIEW_SHAPES);
    assert_no_alloc(|| {
        for i in 0..90 {
            shapes.clear();
            let skin = PreviewSkin {
                overlay_above_number: i % 2 == 0,
                cursor_centre: i % 3 == 0,
                ..skin
            };
            draw(&mut shapes, &strip, &skin, &images);
        }
    });
    assert_eq!(shapes.len(), MAX_PREVIEW_SHAPES);
}
