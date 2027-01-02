//! The settings panel's motion does not touch the allocator once warm: the groups rising as
//! it opens, the controls' own animations, the band under the focused row, the changed dots,
//! the restart badge's flash, the strip's marker and the key bindings page sliding in and out.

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
    KeyLabels, KeyValue, PAGE_SECTION, RowKind, RowLabels, RowSpec, SettingsInput, SettingsLabels,
    SettingsLayout, SettingsScreen, SettingsView,
};
use slam_ui::theme::Theme;

slam_testkit::install_counting_allocator!();

const STEP_NS: u64 = 40_000_000;

fn specs() -> Vec<RowSpec> {
    let row = |section, kind, restart_required| RowSpec {
        section,
        kind,
        restart_required,
        group: 0,
    };
    vec![
        row(0, RowKind::Nav, false),
        row(
            0,
            RowKind::Slider {
                min: 0.0,
                max: 100.0,
                step: 1.0,
                value: 30.0,
            },
            true,
        ),
        row(0, RowKind::Toggle { value: true }, true),
        row(
            0,
            RowKind::Segmented {
                options: 2,
                selected: 0,
            },
            true,
        ),
        row(
            0,
            RowKind::Dropdown {
                options: 12,
                selected: 3,
            },
            false,
        ),
        row(
            PAGE_SECTION,
            RowKind::Bind {
                value: KeyValue::Key(29),
                alt: false,
            },
            false,
        ),
        row(
            PAGE_SECTION,
            RowKind::Bind {
                value: KeyValue::Empty,
                alt: true,
            },
            false,
        ),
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
    let many: Vec<String> = (0..12).map(|i| format!("{} Hz", 60 + i)).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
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
        sections: vec!["Audio".into()],
        rows: vec![
            row("Key bindings", "", &[]),
            row("Master", "%", &[]),
            row(
                "A toggle with a name too long to fit its column at all",
                "",
                &[],
            ),
            row("Mode", "", &["One", "Two"]),
            row("Rate", "", &many),
            row("Left", "", &[]),
            row("Left (alt)", "", &[]),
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
            ..KeyLabels::default()
        },
    }
}

#[test]
fn the_panels_motion_pushes_without_allocating_once_warm() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut glyphs = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme::default();
    let specs = specs();
    let mut screen = SettingsScreen::new(&specs, 1);
    screen.set_search_texts(
        labels()
            .rows
            .iter()
            .map(|row| Box::<str>::from(row.label.as_str()))
            .collect(),
    );
    let mut view = SettingsView::new(registry, theme, &specs, &labels());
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
    let pose = Pose {
        opacity: 1.0,
        offset: 0.0,
        scale: 1.0,
        stage: slam_ui::screen::Stage::Rest,
    };
    let layout = SettingsLayout::new(1280.0, 720.0, &theme.settings());
    let mut now = 0_u64;
    let mut frames = |screen: &mut SettingsScreen, count: usize, glyphs: &mut _| {
        for _ in 0..count {
            now += STEP_NS;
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
        }
    };
    let slot = |screen: &SettingsScreen, row| screen.slot(row);
    let mut cycle = |screen: &mut SettingsScreen, glyphs: &mut _, i: usize| {
        // The panel opens: the list rises; the band, dots and the badges move.
        frames(screen, 4, glyphs);
        screen.set_changed(1, i.is_multiple_of(2));
        screen.set_changed(2, i % 2 == 1);
        screen.input(SettingsInput::Down, &layout);
        screen.input(SettingsInput::Down, &layout);
        // A toggle's knob stretches; a segmented plate slides.
        screen.input(SettingsInput::Activate, &layout);
        frames(screen, 6, glyphs);
        screen.input(SettingsInput::Down, &layout);
        screen.input(SettingsInput::Activate, &layout);
        frames(screen, 6, glyphs);
        // A slider grabbed, dragged and let go: its bubble, ring and chip.
        screen.input(SettingsInput::Up, &layout);
        screen.input(SettingsInput::Up, &layout);
        let widget = layout.widget(slot(screen, 1));
        let (x, y) = (widget.x + 20.0, widget.y + widget.height / 2.0);
        screen.input(SettingsInput::PointerMove { x, y }, &layout);
        screen.input(SettingsInput::PointerPress { x, y }, &layout);
        frames(screen, 3, glyphs);
        screen.input(SettingsInput::PointerMove { x: x + 40.0, y }, &layout);
        frames(screen, 3, glyphs);
        screen.input(SettingsInput::PointerRelease, &layout);
        frames(screen, 8, glyphs);
        // A list opens (the panel scrolls to show it) and closes.
        screen.input(SettingsInput::Down, &layout);
        screen.input(SettingsInput::Down, &layout);
        screen.input(SettingsInput::Down, &layout);
        screen.input(SettingsInput::Down, &layout);
        screen.input(SettingsInput::Activate, &layout);
        frames(screen, 6, glyphs);
        screen.input(SettingsInput::Back, &layout);
        frames(screen, 6, glyphs);
        // The key bindings page slides in over the list, and back.
        screen.open_page();
        frames(screen, 8, glyphs);
        screen.close_page();
        frames(screen, 8, glyphs);
        // A search: the counts on the strip's icons pop in, bump and fade out.
        screen.input(SettingsInput::Type('o'), &layout);
        frames(screen, 6, glyphs);
        screen.input(SettingsInput::Type('p'), &layout);
        frames(screen, 6, glyphs);
        screen.input(SettingsInput::Erase, &layout);
        screen.input(SettingsInput::Erase, &layout);
        frames(screen, 8, glyphs);
        // The reset button comes and goes.
        screen.input(SettingsInput::ResetRow, &layout);
        frames(screen, 3, glyphs);
        screen.input(SettingsInput::ResetRowRelease, &layout);
        frames(screen, 3, glyphs);
    };
    // Warm: the first cycles lay out and grow what they need.
    for i in 0..3 {
        cycle(&mut screen, &mut glyphs, i);
    }
    assert_no_alloc(|| {
        for i in 0..30 {
            cycle(&mut screen, &mut glyphs, i);
        }
    });
}
