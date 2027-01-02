//! A dropdown with notes and the number field under it (ADR-0321): the screen
//! places them as they are drawn, the numbers follow the screen's, and a steady frame does
//! not allocate.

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
    FIELD_LINE_CELLS, FIELD_ROW_CELLS, FieldTexts, RowKind, RowLabels, RowSpec, RowValue,
    SettingsAction, SettingsInput, SettingsLabels, SettingsLayout, SettingsScreen, SettingsView,
    measure_options, measure_rows,
};
use slam_ui::theme::Theme;
use slam_ui::widgets::EditKey;
use slam_ui::widgets::{NoteValue, OptionNote, OptionNotes};

slam_testkit::install_counting_allocator!();

fn next_now() -> u64 {
    static NOW: AtomicU64 = AtomicU64::new(1_000_000_000);
    NOW.fetch_add(20_000_000, Ordering::Relaxed)
}

#[test]
fn a_list_with_notes_is_hit_where_it_is_and_drawn_without_allocating() {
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
        row(RowKind::Dropdown {
            options: 3,
            selected: 0,
        }),
        row(RowKind::Field {
            min: 30,
            max: 8000,
            value: 750,
        }),
    ];
    let item = |note: &str, value| OptionNote {
        note: note.into(),
        value,
        closed: String::new(),
    };
    let labels = SettingsLabels {
        title: "Settings".into(),
        groups: vec!["Group".into()],
        help_mark: "?".into(),
        sections: vec!["Frames".into()],
        rows: vec![
            RowLabels {
                label: "Frame rate".into(),
                options: vec!["2x".into(), "8x".into(), "Custom".into()],
                notes: OptionNotes {
                    items: vec![
                        item("quiet", NoteValue::Live(0)),
                        item("loud", NoteValue::Live(2)),
                        item("any number", NoteValue::None),
                    ],
                    unit: " FPS".into(),
                },
                ..RowLabels::default()
            },
            RowLabels {
                unit: " FPS".into(),
                field: FieldTexts {
                    hints: vec!["Enter".into(), "apply".into()],
                    error: "From 30 to 8000 FPS".into(),
                },
                ..RowLabels::default()
            },
        ],
        ..SettingsLabels::default()
    };
    let layout = SettingsLayout::new(1280.0, 720.0, &theme.settings());
    let mut screen = SettingsScreen::new(&specs, 1);
    let grows = measure_rows(Arc::clone(&registry), &layout, &specs, &labels);
    let options = measure_options(Arc::clone(&registry), &layout, &specs, &labels);
    for (row, (grow, options)) in grows.into_iter().zip(options).enumerate() {
        screen.set_grow(row, grow);
        screen.set_option_grows(row, options);
    }
    screen.set_hotkey_hints(true);
    screen.set_live_numbers([288, 576, 1152, 0, 0, 0, 0, 0]);
    assert_eq!(screen.cells(0), {
        let grow = screen.snapshot().grow[0];
        slam_ui::settings_screen::FIELD_CELLS + grow.total()
    });
    assert_eq!(screen.cells(1), FIELD_ROW_CELLS);

    // The second option, clicked where the layout puts it.
    let boxed = layout.dropdown_at_g(screen.slot(0), 3, screen.snapshot().grow[0]);
    assert!(boxed.is_noted());
    assert!(!layout.dropdown_at(screen.slot(0), 3).is_noted());
    let middle = |r: slam_ui::menu::Rect| (r.x + r.width / 2.0, r.y + r.height / 2.0);
    let (x, y) = middle(boxed.bounds);
    screen.input(SettingsInput::PointerMove { x, y }, &layout);
    screen.input(SettingsInput::PointerPress { x, y }, &layout);
    screen.input(SettingsInput::PointerRelease, &layout);
    let (x, y) = middle(boxed.option(1));
    screen.input(SettingsInput::PointerMove { x, y }, &layout);
    assert_eq!(
        screen.input(SettingsInput::PointerPress { x, y }, &layout),
        Some(SettingsAction::Changed {
            row: 0,
            value: RowValue::Choice(1),
        })
    );
    screen.input(SettingsInput::PointerRelease, &layout);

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
        ShapeBatch::with_capacity(2048),
        SpriteBatch::with_capacity(4096),
    );
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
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
        // Typed into the field: a number out of range, one in it, and back.
        screen.begin_field(1);
        assert_eq!(screen.cells(1), FIELD_ROW_CELLS + FIELD_LINE_CELLS);
        for (text, end) in [
            ("9000", SettingsInput::Activate),
            ("750", SettingsInput::Back),
        ] {
            screen.input(SettingsInput::Edit(EditKey::SelectAll), &layout);
            for c in text.chars() {
                screen.input(SettingsInput::Type(c), &layout);
                frame(screen, glyphs);
            }
            screen.input(end, &layout);
            for _ in 0..4 {
                frame(screen, glyphs);
            }
        }
        assert_eq!(screen.editing_row(), None);
        screen.input(SettingsInput::Up, &layout);
        // Opened, walked to the end, closed; the display changes meanwhile.
        screen.input(SettingsInput::Activate, &layout);
        for _ in 0..16 {
            frame(screen, glyphs);
        }
        screen.set_live_numbers([120, 240, 480, 0, 0, 0, 0, 0]);
        for _ in 0..3 {
            screen.input(SettingsInput::Down, &layout);
            frame(screen, glyphs);
        }
        screen.set_live_numbers([288, 576, 1152, 0, 0, 0, 0, 0]);
        frame(screen, glyphs);
        screen.input(SettingsInput::Back, &layout);
        for _ in 0..16 {
            frame(screen, glyphs);
        }
    };
    for _ in 0..2 {
        flow(&mut screen, &mut glyphs);
    }
    assert_no_alloc(|| flow(&mut screen, &mut glyphs));
}
