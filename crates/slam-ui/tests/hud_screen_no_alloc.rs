//! The HUD layouts screen's steady state does not touch the allocator: input and frames on
//! the update side, `HudScreenView::push` on the draw side once the texts are laid out.

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::hud_screen::{
    Badge, HudMeasure, HudScreen, HudScreenLabels, HudScreenView, LayoutRow, Picture, ScreenLayout,
};
use slam_ui::i18n::Localizer;
use slam_ui::settings_screen::SettingsInput;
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

fn rows() -> Arc<[LayoutRow]> {
    (0..8)
        .map(|i| LayoutRow {
            name: format!("Layout {i}"),
            note: "A note".to_owned(),
            badge: Badge::Independent,
            builtin: i < 2,
        })
        .collect()
}

#[test]
fn input_frame_and_push_do_not_allocate_once_warm() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default();
    let labels = HudScreenLabels::from_localizer(&Localizer::builtin().unwrap());
    let mut measure = HudMeasure::new(Arc::clone(&registry), &theme, &labels);
    let layout = ScreenLayout::new(1280.0, 720.0, &theme, &mut measure, &rows(), false);
    let mut screen = HudScreen::new(0);
    screen.set_rows(rows(), Some(0), 0);
    screen.set_skins(Arc::from(["one".into(), "two".into()]), 0);
    screen.set_picture(Picture::Ready, 0);
    screen.set_thumbs(u64::MAX);

    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(LIMITS)).unwrap();
    let mut view = HudScreenView::new(registry, theme, &labels);
    let mut shapes = ShapeBatch::with_capacity(1024);
    let mut text = SpriteBatch::with_capacity(8192);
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
            slam_ui::screen::Stage::Rest,
            white(),
            None,
            now,
        );
    };
    let frame = screen.frame();
    push(&frame, 0);
    push(&frame, 1);
    // One warm frame with the skins' list open.
    let skin = SettingsInput::PointerPress {
        x: layout.skin_button().centre()[0],
        y: layout.skin_button().centre()[1],
    };
    screen.input(skin, &layout, 2);
    push(&screen.frame(), 1_000_000_000);

    assert_no_alloc(|| {
        for (i, input) in [
            SettingsInput::PointerMove { x: 200.0, y: 300.0 },
            SettingsInput::PointerPress { x: 200.0, y: 300.0 },
            SettingsInput::PointerRelease,
            SettingsInput::Scroll { lines: 2.0 },
            SettingsInput::Down,
            SettingsInput::Up,
            SettingsInput::Activate,
            SettingsInput::Back,
        ]
        .into_iter()
        .chain([skin, SettingsInput::Down, SettingsInput::Back])
        .enumerate()
        {
            let now = 1_000_000 * (i as u64 + 2) + 1_000_000_000;
            std::hint::black_box(screen.input(input, &layout, now));
            std::hint::black_box(screen.poll(now));
            let frame = screen.frame();
            push(&frame, now);
        }
    });
}
