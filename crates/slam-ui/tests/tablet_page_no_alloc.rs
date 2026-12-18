//! The tablet page's steady state does not touch the allocator (ADR-0213): the pen dot
//! moving, an accordion opening and closing, the area dragged, a number typed, the aspect
//! text changing; the update side and `SettingsView::push` once warm.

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
    AreaPreview, RowKind, RowLabels, RowSpec, RowWidget, SettingsInput, SettingsLabels,
    SettingsLayout, SettingsScreen, SettingsView, TABLET_SECTION,
};
use slam_ui::theme::Theme;

slam_testkit::install_counting_allocator!();

const DEVICE: usize = 0;
const AREA: usize = 2;
const NUMBERS: usize = 3;
const FILTER_A: usize = 6;
const FILTER_B: usize = 9;

fn rows() -> Vec<RowSpec> {
    let row = |group, kind| RowSpec {
        section: TABLET_SECTION,
        kind,
        restart_required: false,
        group,
    };
    let slider = RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 1.0,
        value: 10.0,
    };
    vec![
        row(0, RowKind::Device { buttons: 2 }),
        row(1, RowKind::Unsaved),
        row(2, RowKind::Area),
        row(
            2,
            RowKind::Numbers {
                count: 4,
                decimals: 1,
            },
        ),
        row(2, slider),
        row(
            2,
            RowKind::MiniButtons {
                count: 2,
                danger: 2,
            },
        ),
        row(3, RowKind::Filter { on: true }),
        row(3, slider),
        row(3, RowKind::Toggle { value: false }),
        row(3, RowKind::Filter { on: false }),
        row(3, slider),
        row(4, RowKind::Chip { selected: true }),
        row(4, RowKind::Chip { selected: false }),
        row(4, RowKind::ChipAdd),
    ]
}

fn labels() -> SettingsLabels {
    let row = |label: &str, options: &[&str], dynamic: bool| RowLabels {
        label: label.into(),
        unit: "mm".into(),
        options: options.iter().map(|o| (*o).to_owned()).collect(),
        dynamic_label: dynamic,
        ..RowLabels::default()
    };
    SettingsLabels {
        title: "Settings".into(),
        subtitle: "Subtitle".into(),
        groups: vec![
            "".into(),
            "".into(),
            "Tablet area".into(),
            "Filters".into(),
            "Presets".into(),
        ],
        help_mark: "?".into(),
        search_placeholder: "Search".into(),
        no_results: "Nothing".into(),
        sections: vec!["Input".into()],
        rows: vec![
            row("Tablet", &[], true),
            row("Unsaved changes", &["Revert", "Save"], false),
            row("Drag to move", &[], true),
            row("Area", &["Width", "Height", "X", "Y"], false),
            row("Rotation", &[], false),
            row("Buttons", &["Full area", "Delete"], false),
            row("Filter", &[], true),
            row("Strength", &[], false),
            row("Prediction", &[], false),
            row("Filter", &[], true),
            row("Latency", &[], false),
            row("Preset", &[], true),
            row("Preset", &[], true),
            row("Save current", &[], false),
        ],
        restart: "after restart".into(),
        ..SettingsLabels::default()
    }
}

fn dynamic() -> Arc<[Box<str>]> {
    let mut texts = vec![Box::<str>::from(""); 14];
    texts[DEVICE] = "Wacom CTL-470\nOpenTabletDriver 0.6.8 \u{b7} connected".into();
    texts[AREA] = "152 \u{d7} 95 mm".into();
    texts[FILTER_A] = "Devocub Antichatter\n3 settings\n1 of 2 on".into();
    texts[FILTER_B] = "Radial Follow Smoothing\nOff".into();
    texts[11] = "Aim \u{b7} small".into();
    texts[12] = "Stream \u{b7} large".into();
    texts.into()
}

fn next_now() -> u64 {
    static NOW: AtomicU64 = AtomicU64::new(1_000_000_000);
    NOW.fetch_add(16_000_000, Ordering::Relaxed)
}

#[test]
fn the_tablet_page_runs_without_allocating_once_warm() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let specs = rows();
    let mut screen = SettingsScreen::new(&specs, 1);
    screen.set_dynamic_labels(dynamic());
    screen.open_page_at(TABLET_SECTION);
    let mut view = SettingsView::new(registry, theme, &specs, &labels());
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
        ShapeBatch::with_capacity(4096),
        SpriteBatch::with_capacity(8192),
    );
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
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
    let area = |w: f32, h: f32, x: f32| AreaPreview {
        surface: [152.0, 95.0],
        centre: [x, 47.5],
        size: [w, h],
        rotation_deg: 0.0,
    };
    let mut flow = |screen: &mut SettingsScreen, glyphs: &mut _| {
        // The pen dot moving, the area changing with its aspect text.
        for step in 0..8 {
            let x = 40.0 + step as f32 * 9.0;
            screen.set_area(AREA, area(60.0 + step as f32, 33.75, 76.0));
            screen.set_area_pen(AREA, Some([x, 47.5]));
            frame(screen, glyphs);
        }
        screen.set_area_pen(AREA, None);
        frame(screen, glyphs);
        // The accordion: one opens, the other takes over, both close.
        for (row, open) in [(FILTER_A, true), (FILTER_B, true), (FILTER_B, false)] {
            screen.set_filter_expanded(row, open);
            for _ in 0..24 {
                frame(screen, glyphs);
            }
        }
        // The area dragged by its middle, then by a corner.
        {
            let slot = screen.slot(AREA);
            let RowWidget::Area(editor) = *screen.widget(AREA).unwrap() else {
                panic!()
            };
            let map = editor
                .map(&layout.area_field(slot), layout.area_pad())
                .unwrap();
            let from = map.to_pixels([76.0, 47.5]);
            screen.input(
                SettingsInput::PointerPress {
                    x: from[0],
                    y: from[1],
                },
                &layout,
            );
            for step in 1..6 {
                screen.input(
                    SettingsInput::PointerMove {
                        x: from[0] + step as f32 * 6.0,
                        y: from[1] + step as f32 * 2.0,
                    },
                    &layout,
                );
                frame(screen, glyphs);
            }
            screen.input(SettingsInput::PointerRelease, &layout);
            frame(screen, glyphs);
        }
        {
            // A number typed into the first field and committed.
            screen.input(SettingsInput::Scroll { lines: 5.0 }, &layout);
            for _ in 0..60 {
                frame(screen, glyphs);
            }
            let seen = layout.scrolled(screen.shown_scroll());
            let field = seen.number_field(screen.slot(NUMBERS), 4, 0);
            let at = field.centre();
            screen.input(SettingsInput::PointerPress { x: at[0], y: at[1] }, &layout);
            assert_eq!(
                screen.editing_row(),
                Some(NUMBERS),
                "the field takes the typing"
            );
            for c in ['1', '2', '.', '5'] {
                screen.input(SettingsInput::Type(c), &layout);
                frame(screen, glyphs);
            }
            screen.input(SettingsInput::Erase, &layout);
            frame(screen, glyphs);
            screen.input(SettingsInput::Activate, &layout);
            frame(screen, glyphs);
            screen.input(SettingsInput::Scroll { lines: -5.0 }, &layout);
            for _ in 0..60 {
                frame(screen, glyphs);
            }
        }
    };
    // Warm: the same flow, three times (what is typed starts from what the last typed).
    for _ in 0..3 {
        flow(&mut screen, &mut glyphs);
    }
    assert_no_alloc(|| {
        flow(&mut screen, &mut glyphs);
    });
}

#[test]
fn searching_on_the_tablet_page_does_not_allocate() {
    let theme = Theme::default();
    let specs = rows();
    let mut screen = SettingsScreen::new(&specs, 1);
    screen.set_dynamic_labels(dynamic());
    screen.open_page_at(TABLET_SECTION);
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let texts: Arc<[Box<str>]> = (0..14).map(|i| format!("row {i} tablet").into()).collect();
    screen.set_search_texts(texts);
    let flow = |screen: &mut SettingsScreen| {
        for c in ['r', 'o', 'w', ' ', '1'] {
            screen.input(SettingsInput::Type(c), &layout);
        }
        for _ in 0..5 {
            screen.input(SettingsInput::Erase, &layout);
        }
    };
    flow(&mut screen);
    assert_no_alloc(|| flow(&mut screen));
}
