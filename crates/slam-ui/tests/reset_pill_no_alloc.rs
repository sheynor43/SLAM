//! The reset pill (ADR-0210): sliding out with the pointer, a hold filling and draining,
//! and back; the update side and `SettingsView::push` once warm do not allocate.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::screen::Pose;
use slam_ui::settings_screen::{
    RowKind, RowLabels, RowSpec, SettingsInput, SettingsLabels, SettingsLayout, SettingsScreen,
    SettingsView,
};
use slam_ui::theme::Theme;

slam_testkit::install_counting_allocator!();

fn next_now() -> u64 {
    static NOW: AtomicU64 = AtomicU64::new(1_000_000_000);
    NOW.fetch_add(20_000_000, Ordering::Relaxed)
}

#[test]
fn the_reset_pill_slides_and_holds_without_allocating_once_warm() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let row = |kind| RowSpec {
        section: 0,
        kind,
        restart_required: false,
        group: 0,
    };
    let specs = vec![
        row(RowKind::Slider {
            min: 0.0,
            max: 100.0,
            step: 1.0,
            value: 30.0,
        }),
        row(RowKind::Toggle { value: true }),
    ];
    let labels = SettingsLabels {
        title: "Settings".into(),
        subtitle: "".into(),
        groups: vec!["Group".into()],
        help_mark: "?".into(),
        search_placeholder: "Search".into(),
        no_results: "None".into(),
        sections: vec!["Audio".into()],
        rows: vec![
            RowLabels {
                label: "Master".into(),
                unit: "%".into(),
                ..RowLabels::default()
            },
            RowLabels {
                label: "Music".into(),
                ..RowLabels::default()
            },
        ],
        restart: "restart".into(),
        ..SettingsLabels::default()
    };
    let mut screen = SettingsScreen::new(&specs, 1);
    screen.set_changed(0, true);
    screen.set_changed(1, true);
    let mut view = SettingsView::new(registry, theme, &specs, &labels);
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
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(1024),
        SpriteBatch::with_capacity(2048),
    );
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let layout = SettingsLayout::new(1280.0, 720.0, &theme.settings());
    let mut frame = |screen: &mut SettingsScreen, glyphs: &mut _| {
        let now = next_now();
        screen.tick(now, &layout);
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            glyphs,
            1280.0,
            720.0,
            &screen.snapshot(),
            pose,
            white,
            now,
        );
    };
    let mut flow = |screen: &mut SettingsScreen, glyphs: &mut _| {
        // The pointer on a row, then on its pill, held, let go early, held again, away.
        let scrolled = layout.scrolled(screen.shown_scroll());
        let band = scrolled.row_cells(screen.slot(0), screen.cells(0));
        screen.input(
            SettingsInput::PointerMove {
                x: band.x + 30.0,
                y: band.y + band.height / 2.0,
            },
            &layout,
        );
        for _ in 0..16 {
            frame(screen, glyphs);
        }
        let pill = scrolled.reset_pill(screen.slot(0), screen.cells(0));
        let at = [pill.x + pill.width / 2.0, pill.y + pill.height / 2.0];
        screen.input(SettingsInput::PointerMove { x: at[0], y: at[1] }, &layout);
        screen.input(SettingsInput::PointerPress { x: at[0], y: at[1] }, &layout);
        for _ in 0..10 {
            frame(screen, glyphs);
        }
        screen.input(SettingsInput::PointerRelease, &layout);
        for _ in 0..10 {
            frame(screen, glyphs);
        }
        screen.input(SettingsInput::ResetRow, &layout);
        for _ in 0..5 {
            frame(screen, glyphs);
        }
        screen.input(SettingsInput::ResetRowRelease, &layout);
        screen.input(SettingsInput::PointerMove { x: 5.0, y: 5.0 }, &layout);
        for _ in 0..16 {
            frame(screen, glyphs);
        }
    };
    for _ in 0..2 {
        flow(&mut screen, &mut glyphs);
    }
    assert_no_alloc(|| flow(&mut screen, &mut glyphs));
}
