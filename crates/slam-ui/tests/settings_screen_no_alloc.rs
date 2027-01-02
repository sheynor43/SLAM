//! The settings screen's steady state does not touch the allocator: input on the update
//! side and `SettingsView::push` on the draw side once warm.

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_testkit::assert_no_alloc;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};
use slam_ui::screen::Pose;
use slam_ui::settings_screen::{
    KeyLabels, KeyValue, MAX_ROWS, MouseKey, RowKind, RowLabels, RowSpec, SOUNDS_SECTION,
    SettingsAction, SettingsInput, SettingsLabels, SettingsLayout, SettingsScreen, SettingsView,
};
use slam_ui::theme::Theme;
use slam_ui::widgets::BadgeKind;
use slam_ui::widgets::DropdownView;

slam_testkit::install_counting_allocator!();

fn rows() -> Vec<RowSpec> {
    let row = |section, kind| RowSpec {
        section,
        kind,
        restart_required: section == 0,
        group: 0,
    };
    vec![
        row(
            0,
            RowKind::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value: 30.0,
            },
        ),
        row(0, RowKind::Toggle { value: true }),
        row(
            1,
            RowKind::Dropdown {
                options: 3,
                selected: 1,
            },
        ),
        row(
            2,
            RowKind::Key {
                value: KeyValue::Key(29),
            },
        ),
        row(
            2,
            RowKind::Key {
                value: KeyValue::Empty,
            },
        ),
        row(2, RowKind::Button),
    ]
}

fn labels() -> SettingsLabels {
    let row = |label: &str, unit: &str, options: &[&str]| RowLabels {
        label: label.into(),
        unit: unit.into(),
        options: options.iter().map(|o| (*o).to_owned()).collect(),
        button: String::new(),
        shows_value: false,
        trim_zeros: false,
        zero_text: String::new(),
        hint: String::new(),
        dynamic_label: false,
        icon: None,
        icons: Vec::new(),
        centred: false,
        external: false,
        subtitle: String::new(),
        picker: None,
        field: Default::default(),
        notes: Default::default(),
    };
    SettingsLabels {
        toolbar_icon_hint: String::new(),
        toolbar_pin_names: Vec::new(),
        title: "Settings".into(),
        subtitle: "Subtitle".into(),
        groups: vec!["Group".into()],
        help_mark: "?".into(),
        results: vec![],
        rename_hints: vec![],
        search_hints: vec![],
        search_placeholder: "Type to search".into(),
        no_results: "Nothing found".into(),
        back: "Back".into(),
        stable: Default::default(),
        sections: vec!["Audio".into(), "Frame".into(), "Keys".into()],
        rows: vec![
            row("Master", "%", &[]),
            RowLabels {
                hint: "A hint line that is far too long for the column it stands in".into(),
                ..row(
                    "Colours and a name too long to fit its column at all",
                    "",
                    &[],
                )
            },
            row("Rate", "", &["60 Hz", "144 Hz", "Unlimited"]),
            row("Left (1)", "", &[]),
            row("Left (2)", "", &[]),
            RowLabels {
                button: "Not selected".into(),
                shows_value: true,
                ..row("Songs folder", "", &[])
            },
        ],
        restart: "after restart".into(),
        keys: KeyLabels {
            empty: "None".into(),
            prompt: "Press a key...".into(),
            keys: (0..512).map(|i| format!("Key {i}")).collect(),
            mouse: ["Left", "Middle", "Right", "X1", "X2"].map(String::from),
            mods: ["Ctrl+", "Shift+", "Alt+"].map(String::from),
            conflict_title: "Already bound:".into(),
            conflict_current: "Current binding".into(),
            conflict_new: "New binding".into(),
            conflict_keep: "Keep".into(),
            conflict_apply: "Apply".into(),
            primary: "Primary".into(),
            alternative: "Alternative".into(),
            unbind: "Unbind there".into(),
            esc: "Esc".into(),
            cancel: "cancel".into(),
            del: "Del".into(),
            clear: "clear".into(),
            page_title: "Key bindings".into(),
            page_path: "Settings > Input".into(),
            page_placeholder: "Search actions or keys".into(),
            tablet_title: "Tablet".into(),
            tablet_path: "Settings > Input".into(),
            tablet_placeholder: "Search tablet".into(),
            sounds_title: "Sounds".into(),
            sounds_subtitle: "Settings > Audio".into(),
            sounds_search_placeholder: "Search sounds".into(),
            ..KeyLabels::default()
        },
    }
}

#[test]
fn settings_input_does_not_allocate() {
    let layout = SettingsLayout::new(1280.0, 720.0, &Theme::default());
    let mut screen = SettingsScreen::new(&rows(), 3);
    assert_no_alloc(|| {
        for input in [
            SettingsInput::Right,
            SettingsInput::Down,
            SettingsInput::Activate,
            SettingsInput::NextSection,
            SettingsInput::Activate,
            SettingsInput::Down,
            SettingsInput::Back,
            SettingsInput::PointerMove { x: 640.0, y: 300.0 },
            SettingsInput::PointerPress { x: 640.0, y: 300.0 },
            SettingsInput::PointerRelease,
            SettingsInput::PrevSection,
            SettingsInput::Back,
        ] {
            std::hint::black_box(screen.input(input, &layout));
        }
        std::hint::black_box(screen.snapshot());
    });
}

/// A clock that steps 137 ms per call: texts that ride move on every frame.
/// The next frame's time: 137 ms after the last of this test's thread. Each test has its own
/// clock; a clock shared by the tests running in parallel made a test's times depend on how
/// many frames the others drew, so a fade could end inside the checked frames or not.
fn next_now() -> u64 {
    thread_local! {
        static NOW: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }
    NOW.with(|now| {
        let at = now.get();
        now.set(at + 137_000_000);
        at
    })
}

/// Listening, capture, the conflict question and the button, on the keys section (row 3 is
/// the first key row).
fn key_flow(screen: &mut SettingsScreen, layout: &SettingsLayout) {
    use SettingsInput::*;
    screen.input(NextSection, layout);
    screen.input(NextSection, layout);
    screen.input(Activate, layout);
    std::hint::black_box(screen.is_listening());
    let action = screen.input(Captured(KeyValue::Key(30)), layout);
    if let Some(SettingsAction::KeyCaptured { row, key }) = action {
        screen.set_key(row, key);
    }
    screen.input(Down, layout);
    screen.input(Activate, layout);
    screen.input(Back, layout);
    screen.input(Activate, layout);
    screen.input(Clear, layout);
    screen.input(Activate, layout);
    let action = screen.input(Captured(KeyValue::Mouse(MouseKey::Left)), layout);
    if let Some(SettingsAction::KeyCaptured { row, key }) = action {
        screen.ask_conflict(row, key, Some(3));
    }
    std::hint::black_box(screen.snapshot());
    screen.input(Right, layout);
    screen.input(Left, layout);
    screen.input(Right, layout);
    screen.input(Activate, layout);
    screen.input(Down, layout);
    std::hint::black_box(screen.input(Activate, layout));
    screen.input(PrevSection, layout);
    screen.input(PrevSection, layout);
}

#[test]
fn key_input_does_not_allocate() {
    let layout = SettingsLayout::new(1280.0, 720.0, &Theme::default());
    let mut screen = SettingsScreen::new(&rows(), 3);
    assert_no_alloc(|| {
        key_flow(&mut screen, &layout);
        key_flow(&mut screen, &layout);
    });
}

#[test]
fn the_view_pushes_without_allocating_once_warm() {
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
    let mut screen = SettingsScreen::new(&specs, 3);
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
        ShapeBatch::with_capacity(256),
        SpriteBatch::with_capacity(1024),
    );
    let pose = Pose {
        opacity: 0.5,
        offset: 0.05,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let mut frame = |screen: &SettingsScreen, width: f32, height: f32, glyphs: &mut _| {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            glyphs,
            width,
            height,
            &screen.snapshot(),
            pose,
            white,
            next_now(),
        );
    };
    // Warm: every section and an open list, at each size.
    for _ in 0..2 {
        frame(&screen, 1280.0, 720.0, &mut glyphs);
        screen.input(SettingsInput::Right, &layout);
        frame(&screen, 800.0, 600.0, &mut glyphs);
        // Typing into the slider's value (ADR-0173).
        screen.input(SettingsInput::Activate, &layout);
        screen.input(SettingsInput::Type('1'), &layout);
        frame(&screen, 1280.0, 720.0, &mut glyphs);
        screen.input(SettingsInput::Back, &layout);
        screen.input(SettingsInput::NextSection, &layout);
        screen.input(SettingsInput::Activate, &layout);
        frame(&screen, 1280.0, 720.0, &mut glyphs);
        screen.input(SettingsInput::Back, &layout);
        screen.input(SettingsInput::PrevSection, &layout);
    }
    // Warm the keys section: listening and the question, and the button that shows a path,
    // short and longer than the button.
    let paths: [Arc<str>; 3] = [
        Arc::from("D:/osu!/Songs"),
        Arc::from(
            "/home/player/.local/share/osu-wine/osu!/drive_c/users/steamuser/Games/osu/Songs/with/an/\u{00e9}normously/long/path/that/never/fits",
        ),
        Arc::from(""),
    ];
    for _ in 0..2 {
        screen.input(SettingsInput::NextSection, &layout);
        screen.input(SettingsInput::NextSection, &layout);
        for path in &paths {
            screen.set_value_text(Arc::clone(path));
            frame(&screen, 1280.0, 720.0, &mut glyphs);
            frame(&screen, 800.0, 600.0, &mut glyphs);
            frame(&screen, 1280.0, 720.0, &mut glyphs);
        }
        screen.input(SettingsInput::PrevSection, &layout);
        screen.input(SettingsInput::PrevSection, &layout);
    }
    for _ in 0..2 {
        screen.input(SettingsInput::NextSection, &layout);
        screen.input(SettingsInput::NextSection, &layout);
        screen.input(SettingsInput::Activate, &layout);
        frame(&screen, 1280.0, 720.0, &mut glyphs);
        screen.input(SettingsInput::Back, &layout);
        screen.ask_conflict(3, KeyValue::Mouse(MouseKey::X2), Some(4));
        frame(&screen, 1280.0, 720.0, &mut glyphs);
        screen.input(SettingsInput::Back, &layout);
        frame(&screen, 800.0, 600.0, &mut glyphs);
        screen.input(SettingsInput::PrevSection, &layout);
        screen.input(SettingsInput::PrevSection, &layout);
    }
    // A resize lays everything out again, allocating; end on the measured size.
    frame(&screen, 1280.0, 720.0, &mut glyphs);
    assert_no_alloc(|| {
        for i in 0..40 {
            key_flow(&mut screen, &layout);
            screen.set_value_text(Arc::clone(&paths[i % 3]));
            frame(&screen, 1280.0, 720.0, &mut glyphs);
            // The frames of each state of the keys section.
            screen.input(SettingsInput::NextSection, &layout);
            screen.input(SettingsInput::NextSection, &layout);
            screen.input(SettingsInput::Activate, &layout);
            frame(&screen, 1280.0, 720.0, &mut glyphs);
            screen.input(SettingsInput::Back, &layout);
            screen.ask_conflict(3, KeyValue::Key(300), None);
            frame(&screen, 1280.0, 720.0, &mut glyphs);
            screen.input(SettingsInput::Back, &layout);
            frame(&screen, 1280.0, 720.0, &mut glyphs);
            screen.input(SettingsInput::PrevSection, &layout);
            screen.input(SettingsInput::PrevSection, &layout);
            // A slider that changes every frame, sections, an open list.
            screen.input(SettingsInput::Right, &layout);
            if i % 10 == 5 {
                screen.input(SettingsInput::NextSection, &layout);
                screen.input(SettingsInput::Activate, &layout);
            }
            if i % 10 == 9 {
                screen.input(SettingsInput::Back, &layout);
                screen.input(SettingsInput::PrevSection, &layout);
            }
            // The pointer moves and presses between frames.
            screen.input(SettingsInput::PointerMove { x: 300.0, y: 200.0 }, &layout);
            screen.input(SettingsInput::PointerPress { x: 100.0, y: 150.0 }, &layout);
            screen.input(SettingsInput::PointerMove { x: 130.0, y: 152.0 }, &layout);
            frame(&screen, 1280.0, 720.0, &mut glyphs);
            screen.input(SettingsInput::PointerMove { x: 160.0, y: 152.0 }, &layout);
            screen.input(SettingsInput::PointerRelease, &layout);
            frame(&screen, 1280.0, 720.0, &mut glyphs);
        }
    });
    assert!(shapes.len() >= 3);
}

/// A new songs folder swaps a skin dropdown view in on the draw thread. It is built at
/// scale 1.0 on the library thread and lays its options out again at the screen's scale when
/// first drawn: neither the frame after the swap nor the one that opens the list allocates.
#[test]
fn a_swapped_in_dropdown_view_draws_without_allocating() {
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
    let mut screen = SettingsScreen::new(&specs, 3);
    let mut view = SettingsView::new(Arc::clone(&registry), theme, &specs, &labels());
    let options = ["60 Hz", "144 Hz", "Unlimited"];
    let mut spare = DropdownView::new(Arc::clone(&registry), theme, &options);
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
        ShapeBatch::with_capacity(256),
        SpriteBatch::with_capacity(1024),
    );
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let layout = SettingsLayout::new(1920.0, 1080.0, &theme);
    let mut frame = |view: &mut SettingsView, screen: &SettingsScreen, glyphs: &mut _| {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            glyphs,
            1920.0,
            1080.0,
            &screen.snapshot(),
            pose,
            white,
            next_now(),
        );
    };
    // Warm at a scale other than 1.0, the Frame section's dropdown open.
    screen.input(SettingsInput::NextSection, &layout);
    screen.input(SettingsInput::Activate, &layout);
    for _ in 0..3 {
        frame(&mut view, &screen, &mut glyphs);
    }
    // The swap happens as the screen is drawn; a closed dropdown is reset by `set_dropdown`.
    screen.set_dropdown(2, 3, 1);
    assert!(view.swap_dropdown(2, &mut spare));
    assert_no_alloc(|| frame(&mut view, &screen, &mut glyphs));
    // Opening the list draws the new options for the first time.
    screen.input(SettingsInput::Activate, &layout);
    assert_no_alloc(|| frame(&mut view, &screen, &mut glyphs));
    assert_no_alloc(|| {
        for _ in 0..10 {
            frame(&mut view, &screen, &mut glyphs);
        }
    });
}

/// A trimmed slider with a hint, a disabled row and a toggle with a two-line hint draw
/// without allocating, whatever the flags.
#[test]
fn hints_and_disabled_rows_draw_without_allocating() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let specs = [
        RowSpec {
            section: 0,
            kind: RowKind::Toggle { value: true },
            restart_required: false,
            group: 0,
        },
        RowSpec {
            section: 0,
            kind: RowKind::Slider {
                min: 0.1,
                max: 10.0,
                step: 0.01,
                value: 1.0,
            },
            restart_required: false,
            group: 0,
        },
    ];
    let labels = SettingsLabels {
        toolbar_icon_hint: String::new(),
        toolbar_pin_names: Vec::new(),
        sections: vec!["Input".into()],
        rows: vec![
            RowLabels {
                label: "High precision".into(),
                hint: "First line\nSecond line".into(),
                ..RowLabels::default()
            },
            RowLabels {
                label: "Sensitivity".into(),
                unit: "x".into(),
                trim_zeros: true,
                hint: "Enable it first".into(),
                ..RowLabels::default()
            },
        ],
        ..SettingsLabels::default()
    };
    let mut screen = SettingsScreen::new(&specs, 1);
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
        ShapeBatch::with_capacity(256),
        SpriteBatch::with_capacity(1024),
    );
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let mut frame = |screen: &SettingsScreen, glyphs: &mut _| {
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
            next_now(),
        );
    };
    for _ in 0..3 {
        for (disabled, hint) in [(false, false), (true, true), (false, true), (true, false)] {
            screen.set_disabled(1, disabled);
            screen.set_hint(0, hint);
            screen.set_hint(1, hint);
            frame(&screen, &mut glyphs);
            screen.input(SettingsInput::Right, &layout);
        }
    }
    assert_no_alloc(|| {
        for i in 0..40 {
            screen.set_disabled(1, i % 2 == 0);
            screen.set_hint(0, i % 3 == 0);
            screen.set_hint(1, i % 2 == 0);
            screen.input(SettingsInput::Right, &layout);
            frame(&screen, &mut glyphs);
        }
    });
}

/// Typing, erasing and clearing the search, and scrolling the rows, touch no allocator
/// (the row texts are given once, at the start).
#[test]
fn search_and_scroll_do_not_allocate() {
    let layout = SettingsLayout::new(1280.0, 720.0, &Theme::default());
    let specs: Vec<RowSpec> = (0..30)
        .map(|i| RowSpec {
            section: i % 2,
            kind: RowKind::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value: 10.0,
            },
            restart_required: false,
            group: 0,
        })
        .collect();
    let mut screen = SettingsScreen::new(&specs, 2);
    let texts: Arc<[Box<str>]> = (0..30)
        .map(|i| format!("row number {i} volume").into_boxed_str())
        .collect();
    screen.set_search_texts(texts);
    // Warm the first use of each path.
    for c in "row 1".chars() {
        screen.input(SettingsInput::Type(c), &layout);
    }
    screen.input(SettingsInput::Back, &layout);
    assert_no_alloc(|| {
        for _ in 0..20 {
            for c in "row number".chars() {
                std::hint::black_box(screen.input(SettingsInput::Type(c), &layout));
            }
            for _ in 0..4 {
                screen.input(SettingsInput::Down, &layout);
                screen.input(SettingsInput::Scroll { lines: 2.0 }, &layout);
            }
            for _ in 0..3 {
                screen.input(SettingsInput::Erase, &layout);
            }
            std::hint::black_box(screen.snapshot());
            screen.input(SettingsInput::Back, &layout);
            screen.input(SettingsInput::Scroll { lines: 50.0 }, &layout);
            screen.input(SettingsInput::Scroll { lines: -50.0 }, &layout);
            screen.input(SettingsInput::NextSection, &layout);
            screen.input(SettingsInput::Down, &layout);
            screen.input(SettingsInput::Type(' '), &layout);
        }
    });
}

#[test]
fn a_name_too_long_for_its_column_is_kept_whole_and_drawn_cut() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let theme = Theme::default();
    let specs = rows();
    let mut texts = labels();
    let long = "Minimise SLAM when switching to another app while it plays a beatmap in full \
                screen, and bring it back when the player switches to it once more";
    texts.rows[0].label = long.into();
    let mut view = SettingsView::new(Arc::clone(&registry), theme, &specs, &texts);
    view.lay_out_for(640.0, 480.0);
    let layout = SettingsLayout::new(640.0, 480.0, &theme.settings());
    let column = layout.label(0).width;
    let (shown, width) = view.shown_label(0).unwrap();
    // The text is kept whole and its size is not shrunk; what is drawn is cut to the
    // column with an ellipsis (ADR-0210). A bigger window scales both together.
    assert_eq!(shown, long);
    assert!(
        width <= column && width > column * 0.5,
        "{width} vs {column}"
    );
    view.lay_out_for(3840.0, 2160.0);
    let (shown, width) = view.shown_label(0).unwrap();
    assert_eq!(shown, long);
    let column = SettingsLayout::new(3840.0, 2160.0, &theme.settings())
        .label(0)
        .width;
    assert!(
        width <= column && width > column * 0.5,
        "{width} vs {column}"
    );
}

/// Wheel scrolling, category clicks, the easing tick and the frames drawn along the way
/// touch no allocator, and a frame draws the lines on screen only (ADR-0133).
#[test]
fn the_continuous_list_scrolls_and_draws_without_allocating() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let specs: Vec<RowSpec> = (0..60)
        .map(|i| RowSpec {
            section: i / 20,
            kind: RowKind::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value: 10.0,
            },
            restart_required: false,
            group: 0,
        })
        .collect();
    let labels = SettingsLabels {
        sections: vec!["One".into(), "Two".into(), "Three".into()],
        rows: (0..60)
            .map(|i| RowLabels {
                label: format!("Row {i}"),
                ..RowLabels::default()
            })
            .collect(),
        ..SettingsLabels::default()
    };
    let mut screen = SettingsScreen::new(&specs, 3);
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
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let mut now = 0_u64;
    let mut frame = |screen: &mut SettingsScreen, glyphs: &mut _| {
        now += 16_000_000;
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
            next_now(),
        );
        shapes.len()
    };
    // Warm every line's glyphs: scroll through the whole list.
    for _ in 0..2 {
        for _ in 0..160 {
            screen.input(SettingsInput::Scroll { lines: 1.0 }, &layout);
            for _ in 0..3 {
                frame(&mut screen, &mut glyphs);
            }
        }
        screen.input(SettingsInput::Scroll { lines: -1000.0 }, &layout);
        for _ in 0..60 {
            frame(&mut screen, &mut glyphs);
        }
    }
    let top = frame(&mut screen, &mut glyphs);
    // Sixty rows would draw several times what a window of them does (the cards, the tabs' icons
    // add a few shapes each, ADR-0165).
    assert!(top > 0 && top < 200, "{top} shapes");
    assert_no_alloc(|| {
        for i in 0..200 {
            screen.input(SettingsInput::Scroll { lines: 0.7 }, &layout);
            if i % 50 == 49 {
                screen.input(SettingsInput::NextSection, &layout);
            }
            if i % 70 == 69 {
                screen.input(SettingsInput::Scroll { lines: -1000.0 }, &layout);
            }
            frame(&mut screen, &mut glyphs);
        }
    });
}

#[test]
fn new_dynamic_names_lay_out_without_allocating() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let specs = vec![
        RowSpec {
            section: 0,
            kind: RowKind::Toggle { value: false },
            restart_required: false,
            group: 0,
        };
        3
    ];
    let row = |label: &str| RowLabels {
        label: label.into(),
        unit: String::new(),
        options: Vec::new(),
        button: String::new(),
        shows_value: false,
        trim_zeros: false,
        zero_text: String::new(),
        hint: String::new(),
        dynamic_label: true,
        icon: None,
        icons: Vec::new(),
        centred: false,
        external: false,
        subtitle: String::new(),
        picker: None,
        field: Default::default(),
        notes: Default::default(),
    };
    let labels = SettingsLabels {
        toolbar_icon_hint: String::new(),
        toolbar_pin_names: Vec::new(),
        title: "Settings".into(),
        subtitle: "Subtitle".into(),
        groups: vec!["Group".into()],
        help_mark: "?".into(),
        results: vec![],
        rename_hints: vec![],
        search_hints: vec![],
        search_placeholder: "Type to search".into(),
        no_results: "Nothing found".into(),
        back: "Back".into(),
        stable: Default::default(),
        sections: vec!["Tablet".into()],
        rows: vec![row("Filter"), row("Filter"), row("Filter")],
        restart: "after restart".into(),
        keys: labels().keys,
    };
    let mut screen = SettingsScreen::new(&specs, 1);
    let make = || SettingsView::new(Arc::clone(&registry), theme, &specs, &labels);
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
        ShapeBatch::with_capacity(256),
        SpriteBatch::with_capacity(1024),
    );
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let names: [Arc<[Box<str>]>; 2] = [
        Arc::from(vec![
            "RadialFollowSmoothingTabletSpace".into(),
            "Antichatter".into(),
            "NoiseReduction with a name much longer than any column can show at once".into(),
        ]),
        Arc::from(vec!["".into(), "Smoothing".into(), "OuterRadius".into()]),
    ];
    let mut frame = |view: &mut SettingsView, screen: &SettingsScreen, glyphs: &mut _| {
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
            next_now(),
        );
    };
    // Warm the glyph atlas with every name on another view: the atlas grows for new
    // glyphs, which is not what is checked here.
    let mut warm = make();
    for names in &names {
        screen.set_dynamic_labels(Arc::clone(names));
        frame(&mut warm, &screen, &mut glyphs);
        frame(&mut warm, &screen, &mut glyphs);
    }
    // A fresh view has laid its dynamic rows out only with the static labels and its own
    // warm-up; the names must fit its buffers.
    let mut view = make();
    // Kept alive: freeing the screen's last labels is not the view's business.
    let none: Arc<[Box<str>]> = Arc::from(Vec::<Box<str>>::new());
    screen.set_dynamic_labels(Arc::clone(&none));
    frame(&mut view, &screen, &mut glyphs);
    assert_no_alloc(|| {
        for _ in 0..3 {
            for names in &names {
                screen.set_dynamic_labels(Arc::clone(names));
                frame(&mut view, &screen, &mut glyphs);
            }
        }
    });
}

/// Cards, segmented controls, restart badges, help marks with their popup and the hints under
/// the names of toggles draw without allocating, the pointer sweeping over all of it.
#[test]
fn cards_segments_badges_help_and_hints_draw_without_allocating() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let row = |kind, group, restart_required| RowSpec {
        section: 0,
        kind,
        restart_required,
        group,
    };
    let slider = RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 1.0,
        value: 40.0,
    };
    let specs = vec![
        row(
            RowKind::Segmented {
                options: 3,
                selected: 1,
            },
            0,
            true,
        ),
        row(RowKind::Toggle { value: true }, 0, false),
        row(RowKind::Toggle { value: false }, 0, true),
        row(slider, 1, false),
        row(slider, 1, true),
        row(RowKind::Button, 2, false),
    ];
    let text_row = |label: &str, hint: &str, options: &[&str]| RowLabels {
        label: label.into(),
        options: options.iter().map(|o| (*o).to_owned()).collect(),
        hint: hint.into(),
        unit: "%".into(),
        button: "Open".into(),
        ..RowLabels::default()
    };
    let labels = SettingsLabels {
        title: "Settings".into(),
        subtitle: "Change the way it behaves".into(),
        groups: vec!["Mode".into(), "Levels".into(), "Folders".into()],
        help_mark: "?".into(),
        results: vec![],
        rename_hints: vec![],
        search_hints: vec![],
        sections: vec!["One".into()],
        rows: vec![
            text_row("Backend", "", &["PipeWire", "ALSA", "Pulse"]),
            text_row(
                "Music",
                "Plays a random song of the library in the menu",
                &[],
            ),
            text_row("Hints", "Two short lines\nof a hint", &[]),
            text_row("Master", "A static hint that shows in a popup", &[]),
            text_row("Effects", "Shown under the control when asked to", &[]),
            text_row("Folder", "", &[]),
        ],
        restart: "restart".into(),
        ..labels()
    };
    let mut screen = SettingsScreen::new(&specs, 1);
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
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let mut now = 0_u64;
    let mut frame = |screen: &mut SettingsScreen, glyphs: &mut _| {
        now += 16_000_000;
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
    // One sweep: the pointer over a grid of the window, the keys over the rows, a hint
    // shown and hidden, values changed (they slide), then a frame each.
    let sweep = |screen: &mut SettingsScreen, frame: &mut dyn FnMut(&mut SettingsScreen)| {
        for y in (0..720).step_by(24) {
            for x in (0..640).step_by(20) {
                screen.input(
                    SettingsInput::PointerMove {
                        x: x as f32,
                        y: y as f32,
                    },
                    &layout,
                );
                frame(screen);
            }
        }
        screen.set_hint(1, true);
        screen.set_hint(4, true);
        frame(screen);
        for input in [
            SettingsInput::Down,
            SettingsInput::Activate,
            SettingsInput::Right,
            SettingsInput::Down,
            SettingsInput::Activate,
            SettingsInput::Down,
            SettingsInput::Right,
            SettingsInput::Left,
        ] {
            screen.input(input, &layout);
            frame(screen);
        }
        screen.set_toggle(1, false);
        screen.set_slider(3, 80.0);
        frame(screen);
        screen.set_hint(1, false);
        screen.set_hint(4, false);
        screen.set_toggle(1, true);
        screen.set_slider(3, 40.0);
        frame(screen);
    };
    for _ in 0..2 {
        sweep(&mut screen, &mut |s| frame(s, &mut glyphs));
    }
    assert_no_alloc(|| {
        sweep(&mut screen, &mut |s| frame(s, &mut glyphs));
    });
}

/// Big buttons, tiles, a hold running, a search with its highlights, counter, clear button,
/// key hints and the numbers on the strip's icons draw and run without allocating.
#[test]
fn buttons_tiles_holds_and_the_search_ui_run_without_allocating() {
    use slam_ui::widgets::ButtonIcon;
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let row = |section, group, kind| RowSpec {
        section,
        kind,
        restart_required: false,
        group,
    };
    let specs = vec![
        row(0, 0, RowKind::Button),
        row(0, 0, RowKind::Primary),
        row(0, 1, RowKind::Tile),
        row(0, 1, RowKind::Tile),
        row(0, 1, RowKind::Tile),
        row(0, 2, RowKind::Hold),
        row(
            1,
            3,
            RowKind::Slider {
                min: 0.0,
                max: 10.0,
                step: 1.0,
                value: 3.0,
            },
        ),
    ];
    let named = |label: &str, icon: Option<ButtonIcon>, external: bool, hint: &str| RowLabels {
        label: label.into(),
        hint: hint.into(),
        icon,
        external,
        subtitle: "A short line".into(),
        dynamic_label: label == "Status",
        ..RowLabels::default()
    };
    let icon = Some(ButtonIcon::Msdf(
        slam_ui::settings_screen::icons::Icon::Reset,
    ));
    let labels = SettingsLabels {
        title: "Settings".into(),
        subtitle: "Sub".into(),
        groups: vec!["One".into(), "Tiles".into(), "Danger".into(), "Hit".into()],
        help_mark: "?".into(),
        sections: vec!["General".into(), "Audio".into()],
        rows: vec![
            named("Open the folder", icon, true, ""),
            named("Status", icon, false, ""),
            named("Report a bug", icon, false, ""),
            named("Suggest a feature", icon, false, ""),
            named("Source code", None, false, ""),
            named("Hold to reset", icon, false, ""),
            named("Hit sounds", None, false, "Where the hit is"),
        ],
        results: (0..=MAX_ROWS).map(|n| format!("{n} results")).collect(),
        rename_hints: vec![],
        search_hints: ["\u{2191}\u{2193}", "move", "Enter", "edit", "Esc", "clear"]
            .map(String::from)
            .to_vec(),
        restart: "restart".into(),
        ..labels()
    };
    let mut screen = SettingsScreen::new(&specs, 2);
    screen.set_hotkey_hints(true);
    screen.set_search_texts(
        [
            "open the folder",
            "status",
            "bug",
            "feature",
            "source",
            "reset",
            "hit sounds where the hit is",
        ]
        .iter()
        .map(|t| Box::<str>::from(*t))
        .collect(),
    );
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
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let mut now = 0_u64;
    let mut frame = |screen: &mut SettingsScreen, glyphs: &mut _| {
        now += 16_000_000;
        std::hint::black_box(screen.tick(now, &layout));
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
    let sweep = |screen: &mut SettingsScreen, frame: &mut dyn FnMut(&mut SettingsScreen)| {
        for y in (0..720).step_by(30) {
            for x in (0..640).step_by(40) {
                screen.input(
                    SettingsInput::PointerMove {
                        x: x as f32,
                        y: y as f32,
                    },
                    &layout,
                );
                frame(screen);
            }
        }
        // A hold from the keys: down to the hold button, Enter held for a while.
        for _ in 0..8 {
            screen.input(SettingsInput::Down, &layout);
        }
        screen.input(SettingsInput::Activate, &layout);
        for _ in 0..20 {
            frame(screen);
        }
        screen.input(SettingsInput::ActivateRelease, &layout);
        frame(screen);
        screen.input(SettingsInput::Left, &layout);
        screen.input(SettingsInput::Right, &layout);
        // The search: typed, walked, a section's icon pressed, cleared by its button.
        for c in "hit".chars() {
            screen.input(SettingsInput::Type(c), &layout);
            frame(screen);
        }
        for _ in 0..3 {
            screen.input(SettingsInput::Down, &layout);
            frame(screen);
        }
        for y in (0..720).step_by(30) {
            screen.input(
                SettingsInput::PointerMove {
                    x: 36.0,
                    y: y as f32,
                },
                &layout,
            );
            frame(screen);
        }
        screen.input(SettingsInput::PointerPress { x: 36.0, y: 200.0 }, &layout);
        frame(screen);
        let clear = layout.search_clear();
        screen.input(
            SettingsInput::PointerPress {
                x: clear.x + 2.0,
                y: clear.y + 2.0,
            },
            &layout,
        );
        frame(screen);
        screen.input(SettingsInput::Scroll { lines: -100.0 }, &layout);
        frame(screen);
    };
    for _ in 0..3 {
        sweep(&mut screen, &mut |s| frame(s, &mut glyphs));
    }
    assert_no_alloc(|| {
        sweep(&mut screen, &mut |s| frame(s, &mut glyphs));
    });
}

/// The sprite strip row draws and reports its place without allocating, hovered or not.
#[test]
fn the_strip_row_draws_without_allocating() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let specs = [
        RowSpec {
            section: 0,
            kind: RowKind::Strip,
            restart_required: false,
            group: 0,
        },
        RowSpec {
            section: 0,
            kind: RowKind::Toggle { value: true },
            restart_required: false,
            group: 0,
        },
        RowSpec {
            section: 0,
            kind: RowKind::Status {
                tones: &[BadgeKind::Recommended, BadgeKind::New],
                selected: 0,
            },
            restart_required: false,
            group: 0,
        },
    ];
    let mut screen = SettingsScreen::new(&specs, 1);
    let status = RowLabels {
        label: "Version 0.1.5-alpha".into(),
        options: vec!["UP TO DATE".into(), "UPDATE AVAILABLE".into()],
        ..labels().rows[0].clone()
    };
    let labels = SettingsLabels {
        sections: vec!["Skin".into()],
        groups: vec!["Group".into()],
        rows: vec![labels().rows[0].clone(), labels().rows[0].clone(), status],
        ..SettingsLabels::default()
    };
    let mut view = SettingsView::new(registry, theme, &specs, &labels);
    let white = AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: Extent::new(1, 1),
        uv: UvRect::FULL,
    };
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(256),
        SpriteBatch::with_capacity(1024),
    );
    let mut frame =
        |view: &mut SettingsView, screen: &SettingsScreen, pointer: [f32; 2], glyphs: &mut _| {
            shapes.clear();
            text.clear();
            let mut snapshot = screen.snapshot();
            snapshot.pointer = pointer;
            view.push(
                &mut shapes,
                &mut text,
                glyphs,
                1280.0,
                720.0,
                &snapshot,
                Pose::SHOWN,
                white,
                next_now(),
            );
            std::hint::black_box(view.strip());
        };
    for _ in 0..2 {
        for option in [0, 1] {
            screen.set_status(2, option);
            frame(&mut view, &screen, [0.0, 0.0], &mut glyphs);
            frame(&mut view, &screen, [400.0, 200.0], &mut glyphs);
        }
    }
    assert_no_alloc(|| {
        for i in 0..10 {
            screen.set_status(2, i % 2);
            frame(&mut view, &screen, [0.0, 0.0], &mut glyphs);
            frame(&mut view, &screen, [400.0, 200.0], &mut glyphs);
        }
    });
}

/// The key bindings page open, a row listening, a conflict line, the search typed and cleared,
/// and the nav button with its summary draw and run without allocating.
#[test]
fn the_key_bindings_page_runs_and_draws_without_allocating() {
    use slam_ui::settings_screen::PAGE_SECTION;
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let row = |section, kind, group| RowSpec {
        section,
        kind,
        restart_required: false,
        group,
    };
    let bind = |value, alt, group| row(PAGE_SECTION, RowKind::Bind { value, alt }, group);
    let specs = [
        row(0, RowKind::Nav, 0),
        bind(KeyValue::Key(7), false, 1),
        bind(KeyValue::Mouse(MouseKey::Left), true, 1),
        bind(KeyValue::Key(7), false, 1),
        bind(KeyValue::Empty, true, 1),
        bind(KeyValue::Chord { mods: 1, key: 9 }, false, 2),
        row(PAGE_SECTION, RowKind::Hold, 3),
    ];
    let base = labels().rows[0].clone();
    let named = |label: &str| RowLabels {
        label: label.into(),
        ..base.clone()
    };
    let mut page_labels = SettingsLabels {
        sections: vec!["Input".into()],
        groups: vec![
            "Key bindings".into(),
            "Gameplay".into(),
            "Interface".into(),
            "Danger".into(),
        ],
        keys: labels().keys,
        rows: vec![
            RowLabels {
                subtitle: "7 actions".into(),
                ..named("Edit key bindings")
            },
            named("Left hit"),
            named("Left hit"),
            named("Right hit"),
            named("Right hit"),
            named("Screenshot"),
            named("Hold to reset"),
        ],
        ..SettingsLabels::default()
    };
    page_labels.restart = "after restart".into();
    let mut screen = SettingsScreen::new(&specs, 1);
    let mut view = SettingsView::new(registry, theme, &specs, &page_labels);
    let white = AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: Extent::new(1, 1),
        uv: UvRect::FULL,
    };
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(512),
        SpriteBatch::with_capacity(2048),
    );
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let mut frame = |view: &mut SettingsView, screen: &SettingsScreen, glyphs: &mut _| {
        shapes.clear();
        text.clear();
        let mut snapshot = screen.snapshot();
        snapshot.pointer = [500.0, 300.0];
        view.push(
            &mut shapes,
            &mut text,
            glyphs,
            1280.0,
            720.0,
            &snapshot,
            Pose::SHOWN,
            white,
            next_now(),
        );
    };
    let summaries: [Arc<[Box<str>]>; 2] = [
        Arc::from(vec![Box::from("7 actions"), "".into()]),
        Arc::from(vec![Box::from("7 actions \u{b7} \n1 conflict")]),
    ];
    let conflicts: Arc<[Box<str>]> = Arc::from(vec![
        Box::from(""),
        "".into(),
        "".into(),
        "D is also Right hit".into(),
    ]);
    let none: Arc<[Box<str>]> = Arc::from(Vec::<Box<str>>::new());
    let mut cycle =
        |screen: &mut SettingsScreen, view: &mut SettingsView, glyphs: &mut _, i: usize| {
            screen.set_dynamic_labels(Arc::clone(&summaries[i % 2]));
            frame(view, screen, glyphs);
            screen.input(SettingsInput::Activate, &layout);
            assert!(screen.page_open());
            screen.set_hotkey_hints(true);
            screen.set_key_conflicts(Arc::clone(&conflicts));
            frame(view, screen, glyphs);
            screen.input(SettingsInput::Type('r'), &layout);
            frame(view, screen, glyphs);
            screen.input(SettingsInput::Erase, &layout);
            screen.input(SettingsInput::Right, &layout);
            screen.input(SettingsInput::Activate, &layout);
            frame(view, screen, glyphs);
            screen.input(SettingsInput::Captured(KeyValue::Key(30)), &layout);
            screen.input(SettingsInput::Down, &layout);
            screen.input(SettingsInput::Activate, &layout);
            screen.input(SettingsInput::PointerMove { x: 700.0, y: 400.0 }, &layout);
            frame(view, screen, glyphs);
            screen.input(SettingsInput::Back, &layout);
            screen.set_key_conflicts(Arc::clone(&none));
            frame(view, screen, glyphs);
            screen.input(SettingsInput::Back, &layout);
            assert!(!screen.page_open());
            frame(view, screen, glyphs);
        };
    for i in 0..4 {
        cycle(&mut screen, &mut view, &mut glyphs, i);
    }
    assert_no_alloc(|| {
        for i in 0..20 {
            cycle(&mut screen, &mut view, &mut glyphs, i);
        }
    });
}

/// The changed dots, the reset button with its ring filling, and the holds of both keyboard
/// and pointer run without touching the allocator once warm.
#[test]
fn the_changed_dots_and_the_reset_button_run_without_allocating() {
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
    let mut screen = SettingsScreen::new(&specs, 3);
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
        ShapeBatch::with_capacity(2048),
        SpriteBatch::with_capacity(1024),
    );
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let mut now = 0_u64;
    let mut frame = |screen: &SettingsScreen, glyphs: &mut _, now: u64| {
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
    for row in 0..3 {
        screen.set_changed(row, true);
    }
    let mut round = |screen: &mut SettingsScreen, glyphs: &mut _, now: &mut u64| {
        for input in [
            SettingsInput::ResetRow,
            SettingsInput::ResetRowRelease,
            SettingsInput::Down,
            SettingsInput::ResetRow,
        ] {
            *now += 137_000_000;
            std::hint::black_box(screen.tick(*now, &layout));
            std::hint::black_box(screen.input(input, &layout));
            frame(screen, glyphs, *now);
        }
        // The hold fills over several frames, and the pointer takes over.
        for _ in 0..10 {
            *now += 90_000_000;
            std::hint::black_box(screen.tick(*now, &layout));
            frame(screen, glyphs, *now);
        }
        screen.input(SettingsInput::ResetRowRelease, &layout);
        screen.input(SettingsInput::PointerMove { x: 400.0, y: 200.0 }, &layout);
        screen.input(SettingsInput::PointerPress { x: 400.0, y: 200.0 }, &layout);
        screen.input(SettingsInput::PointerRelease, &layout);
        screen.input(SettingsInput::Up, &layout);
        frame(screen, glyphs, *now);
    };
    for _ in 0..3 {
        round(&mut screen, &mut glyphs, &mut now);
    }
    assert_no_alloc(|| {
        for _ in 0..20 {
            round(&mut screen, &mut glyphs, &mut now);
        }
    });
    assert!(shapes.len() >= 3);
}

/// Sound headers in two cards and the guest rows under the open one: opening, switching,
/// closing and drawing them stay off the allocator (ADR-0255).
#[test]
fn sound_headers_and_their_guests_run_without_allocating() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let row = |group, kind| RowSpec {
        section: SOUNDS_SECTION,
        kind,
        restart_required: false,
        group,
    };
    let sound = RowKind::Sound { on: true };
    let specs = [
        row(0, sound),
        row(1, sound),
        row(2, RowKind::Toggle { value: false }),
        row(2, RowKind::Hold),
    ];
    let text = |label: &str| RowLabels {
        label: label.into(),
        dynamic_label: true,
        ..RowLabels::default()
    };
    let labels = SettingsLabels {
        rows: ["Hover", "Press", "Volume", "Reset"].map(text).to_vec(),
        ..labels()
    };
    let mut screen = SettingsScreen::new(&specs, 3);
    screen.set_guests(2, 2);
    screen.open_page_at(SOUNDS_SECTION);
    screen.set_changed(0, true);
    screen.set_dynamic_labels(Arc::from([
        Box::from("Hover\nSLAM\n2 of 2"),
        Box::from("Press\nSLAM"),
    ]));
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
        ShapeBatch::with_capacity(512),
        SpriteBatch::with_capacity(2048),
    );
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let layout = SettingsLayout::new(1280.0, 720.0, &theme);
    let mut now = 0_u64;
    let mut cycle = |screen: &mut SettingsScreen, glyphs: &mut _| {
        for open in [Some((0, true)), Some((1, true)), Some((1, false)), None] {
            if let Some((row, open)) = open {
                screen.set_filter_expanded(row, open);
            }
            for _ in 0..3 {
                now += 137_000_000;
                std::hint::black_box(screen.tick(now, &layout));
                screen.input(SettingsInput::Down, &layout);
                screen.input(SettingsInput::PointerMove { x: 640.0, y: 300.0 }, &layout);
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
            }
        }
    };
    for _ in 0..2 {
        cycle(&mut screen, &mut glyphs);
    }
    assert_no_alloc(|| {
        for _ in 0..5 {
            cycle(&mut screen, &mut glyphs);
        }
    });
}

/// The panel in the stable interface's style (ADR-0320) takes input and draws, a slider
/// moving, a list opening and the pointer pressing, without allocating once warm.
#[test]
fn the_stable_panel_runs_and_draws_without_allocating() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme {
        ui_stable: true,
        ..Theme::default()
    };
    let specs = rows();
    let mut screen = SettingsScreen::new(&specs, 3);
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
        ShapeBatch::with_capacity(256),
        SpriteBatch::with_capacity(1024),
    );
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    // The stable panel on a 1280x720 window: 705 of its 1080 lines' pixels wide.
    let (width, height) = (470.0, 720.0);
    let layout = SettingsLayout::new(width, height, &theme);
    assert!(layout.is_stable());
    screen.tick(next_now(), &layout);
    let paths: [Arc<str>; 2] = [Arc::from("D:/osu!/Songs"), Arc::from("")];
    let mut frame = |screen: &SettingsScreen, glyphs: &mut _| {
        shapes.clear();
        text.clear();
        view.push(
            &mut shapes,
            &mut text,
            glyphs,
            width,
            height,
            &screen.snapshot(),
            pose,
            white,
            next_now(),
        );
    };
    let mut step = |screen: &mut SettingsScreen, glyphs: &mut _, i: usize| {
        screen.set_value_text(Arc::clone(&paths[i % 2]));
        screen.input(SettingsInput::Right, &layout);
        frame(screen, glyphs);
        screen.input(SettingsInput::NextSection, &layout);
        screen.input(SettingsInput::Activate, &layout);
        frame(screen, glyphs);
        screen.input(SettingsInput::Back, &layout);
        screen.input(SettingsInput::NextSection, &layout);
        frame(screen, glyphs);
        screen.input(SettingsInput::PrevSection, &layout);
        screen.input(SettingsInput::PrevSection, &layout);
        screen.input(SettingsInput::PointerMove { x: 200.0, y: 300.0 }, &layout);
        screen.input(SettingsInput::PointerPress { x: 200.0, y: 300.0 }, &layout);
        screen.input(SettingsInput::PointerRelease, &layout);
        screen.input(SettingsInput::Scroll { lines: 1.0 }, &layout);
        screen.tick(next_now(), &layout);
        frame(screen, glyphs);
        screen.input(SettingsInput::Scroll { lines: -1.0 }, &layout);
        screen.tick(next_now(), &layout);
        frame(screen, glyphs);
    };
    for i in 0..4 {
        step(&mut screen, &mut glyphs, i);
    }
    assert_no_alloc(|| {
        for i in 0..20 {
            step(&mut screen, &mut glyphs, i);
        }
    });
}
