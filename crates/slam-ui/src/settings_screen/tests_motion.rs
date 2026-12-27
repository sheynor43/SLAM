//! The panel's layout and motion (ADR-0210): lists that open downward and scroll into view,
//! names and values that wrap, the band under the pointed row, the groups rising as the
//! panel opens and the key bindings page sliding over the list.

use super::*;
use crate::theme::Animations;
use slam_render::shape::{ShapeBatch, ShapeVertex};
use slam_render::sprite::SpriteBatch;

const MS: u64 = 1_000_000;

fn theme() -> Theme {
    Theme::default()
}

fn layout() -> SettingsLayout {
    SettingsLayout::new(1280.0, 720.0, &theme())
}

/// The layout the view draws with.
fn panel_layout() -> SettingsLayout {
    SettingsLayout::new(1280.0, 720.0, &theme().settings())
}

fn spec(kind: RowKind) -> RowSpec {
    RowSpec {
        section: 0,
        kind,
        restart_required: false,
        group: 0,
    }
}

fn slider() -> RowSpec {
    spec(RowKind::Slider {
        min: 0.0,
        max: 100.0,
        step: 1.0,
        value: 50.0,
    })
}

fn toggle() -> RowSpec {
    spec(RowKind::Toggle { value: false })
}

fn dropdown(options: usize) -> RowSpec {
    spec(RowKind::Dropdown {
        options,
        selected: 0,
    })
}

/// Pushes `snapshot` at `now_ns` into fresh batches; the view keeps what it animates.
fn push(view: &mut SettingsView, snapshot: &SettingsSnapshot, now_ns: u64) -> ShapeBatch {
    push_at(view, snapshot, now_ns, 0.0)
}

/// [`push`] with the panel moved by `offset` of its width (-1: out of the screen).
fn push_at(
    view: &mut SettingsView,
    snapshot: &SettingsSnapshot,
    now_ns: u64,
    offset: f32,
) -> ShapeBatch {
    push_split(view, snapshot, now_ns, offset).0
}

/// [`push_at`] with the layers the application draws ([`PanelLayers`]).
fn push_split(
    view: &mut SettingsView,
    snapshot: &SettingsSnapshot,
    now_ns: u64,
    offset: f32,
) -> (ShapeBatch, PanelLayers) {
    use slam_render::atlas::{AtlasRegion, UvRect};
    use slam_render::hal::Origin;
    use slam_render::textures::TextureId;
    use slam_text::{GlyphAtlasConfig, glyph_atlas};
    let limits = slam_render::Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(registry, &GlyphAtlasConfig::new(limits)).unwrap();
    let white = AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: slam_render::Extent::new(1, 1),
        uv: UvRect::FULL,
    };
    let mut shapes = ShapeBatch::with_capacity(4096);
    let mut text = SpriteBatch::with_capacity(4096);
    let layers = view.push(
        &mut shapes,
        &mut text,
        &mut glyphs,
        1280.0,
        720.0,
        snapshot,
        crate::screen::Pose {
            opacity: 1.0,
            offset,
            ..crate::screen::Pose::SHOWN
        },
        white,
        now_ns,
    );
    (shapes, layers)
}

/// Pushes a frame every 100 ms from `from` to `to`, as the shell draws every frame (a gap
/// longer than a quarter of a second is a panel opening again); the last frame.
fn run(view: &mut SettingsView, snapshot: &SettingsSnapshot, from: u64, to: u64) -> ShapeBatch {
    let mut at = from;
    loop {
        let shapes = push(view, snapshot, at.min(to));
        if at >= to {
            return shapes;
        }
        at += 100 * MS;
    }
}

fn view_of(rows: &[RowSpec], theme: Theme, labels: &[(&str, &[&str])]) -> SettingsView {
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        groups: vec!["G".to_owned()],
        rows: labels
            .iter()
            .map(|(label, options)| RowLabels {
                label: (*label).to_owned(),
                options: options.iter().map(|o| (*o).to_owned()).collect(),
                ..RowLabels::default()
            })
            .collect(),
        ..SettingsLabels::default()
    };
    SettingsView::new(
        Arc::new(slam_text::FontRegistry::with_builtin()),
        theme,
        rows,
        &labels,
    )
}

/// The sum of the vertical positions of every corner drawn: lower things make it larger.
fn height_sum(shapes: &ShapeBatch) -> f32 {
    shapes.vertices().iter().map(|v| v.position[1]).sum()
}

#[test]
fn a_dropdown_at_the_end_opens_downward_and_the_panel_scrolls_to_show_its_list() {
    let mut rows = vec![slider(); 12];
    rows.push(dropdown(8));
    let mut s = SettingsScreen::new(&rows, 1);
    let l = layout();
    // The last row has the focus; its list would reach below the content.
    for _ in 0..12 {
        s.input(SettingsInput::Down, &l);
    }
    assert_eq!(s.focus(), 12);
    let mut now = 0;
    for _ in 0..80 {
        now += 16 * MS;
        s.tick(now, &l);
    }
    let slot = s.slot(12);
    let list = |s: &SettingsScreen| {
        l.scrolled(s.shown_scroll())
            .dropdown_at_g(slot, 8, s.grow(12))
            .list()
    };
    let content = l.content();
    let before = list(&s);
    assert!(
        before.y + before.height > content.y + content.height,
        "it overflows"
    );
    s.input(SettingsInput::Activate, &l);
    for _ in 0..120 {
        now += 16 * MS;
        s.tick(now, &l);
    }
    let after = list(&s);
    assert!(
        after.y > l.scrolled(s.shown_scroll()).row(slot).y,
        "downward"
    );
    assert!(
        after.y + after.height <= content.y + content.height + 0.5,
        "the whole list is in view: {after:?} in {content:?}"
    );
    // Closing it lets the list go back to where it ends.
    s.input(SettingsInput::Back, &l);
    for _ in 0..120 {
        now += 16 * MS;
        s.tick(now, &l);
    }
    assert!(s.shown_scroll() <= s.scroll() + 0.01);
    assert!(s.scroll() <= (s.lines() as f32 - l.visible_rows()).max(0.0) + 0.01);
}

#[test]
fn the_scroll_to_show_a_list_is_animated_not_a_jump() {
    let mut rows = vec![slider(); 12];
    rows.push(dropdown(8));
    let mut s = SettingsScreen::new(&rows, 1);
    let l = layout();
    for _ in 0..12 {
        s.input(SettingsInput::Down, &l);
    }
    let mut now = 0;
    for _ in 0..80 {
        now += 16 * MS;
        s.tick(now, &l);
    }
    let rest = s.shown_scroll();
    s.input(SettingsInput::Activate, &l);
    assert!(s.scroll() > rest, "the target moved");
    assert_eq!(s.shown_scroll(), rest, "the shown scroll has not yet");
    now += 16 * MS;
    s.tick(now, &l);
    assert!(s.shown_scroll() > rest && s.shown_scroll() < s.scroll());
}

#[test]
fn a_wrapped_name_pushes_the_widget_down_and_lengthens_the_row() {
    let dropdown = RowSpec {
        section: 0,
        kind: RowKind::Dropdown {
            options: 3,
            selected: 0,
        },
        restart_required: false,
        group: 0,
    };
    let rows = [dropdown, toggle()];
    let mut s = SettingsScreen::new(&rows, 1);
    let plain = s.cells(0);
    let l = layout();
    let before = l.widget(s.slot(0));
    s.set_grow(
        0,
        Grow {
            label: LINE_CELLS,
            value: 0,
            hint: 0,
            ..Grow::default()
        },
    );
    assert_eq!(s.cells(0), plain + u16::from(LINE_CELLS));
    let after = l.widget_g(s.slot(0), s.grow(0));
    assert!((after.y - before.y - f32::from(LINE_CELLS) * l.cell()).abs() < 0.01);
    // The next row moved down with it.
    assert_eq!(s.slot(1), usize::from(s.slot(0) as u16 + s.cells(0)));
    // A value on two lines makes the control taller, not lower.
    s.set_grow(
        0,
        Grow {
            label: 0,
            value: LINE_CELLS,
            hint: 0,
            ..Grow::default()
        },
    );
    let tall = l.widget_g(s.slot(0), s.grow(0));
    assert!((tall.height - before.height - f32::from(LINE_CELLS) * l.cell()).abs() < 0.01);
    assert!((tall.y - before.y).abs() < 0.01);
}

#[test]
fn a_toggle_without_its_hint_adds_no_hint_lines_but_wraps_its_name_in_place() {
    let mut s = SettingsScreen::new(&[toggle()], 1);
    s.set_grow(
        0,
        Grow {
            label: LINE_CELLS,
            value: 0,
            hint: LINE_CELLS,
            ..Grow::default()
        },
    );
    assert_eq!(
        s.grow(0),
        Grow {
            label: LINE_CELLS,
            value: 0,
            hint: 0,
            ..Grow::default()
        }
    );
    s.set_hint(0, true);
    assert_eq!(s.grow(0).hint, LINE_CELLS);
}

#[test]
fn measuring_finds_the_names_and_values_that_wrap() {
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let theme = theme().settings();
    let layout = SettingsLayout::new(420.0, 720.0, &theme);
    let rows = [toggle(), toggle(), dropdown(2), dropdown(2), slider()];
    let long = "A name that is a good deal too long to fit the column of a toggle in one line";
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        groups: vec!["G".to_owned()],
        restart: "restart".to_owned(),
        rows: vec![
            RowLabels {
                label: "Short".into(),
                ..RowLabels::default()
            },
            RowLabels {
                label: long.into(),
                ..RowLabels::default()
            },
            RowLabels {
                label: "Monitor".into(),
                options: vec!["One".into(), "Two".into()],
                ..RowLabels::default()
            },
            RowLabels {
                label: "Monitor".into(),
                options: vec![
                    "One".into(),
                    "1: DELL Ultra Sharp Something Very Long Indeed (2560 x 1440) on the left"
                        .into(),
                ],
                ..RowLabels::default()
            },
            RowLabels {
                label: long.into(),
                ..RowLabels::default()
            },
        ],
        ..SettingsLabels::default()
    };
    let grows = measure_rows(Arc::clone(&registry), &layout, &rows, &labels);
    assert_eq!(grows.len(), rows.len());
    assert_eq!(grows[0], Grow::default());
    assert_eq!(
        grows[1].label, LINE_CELLS,
        "a long toggle name takes two lines"
    );
    assert_eq!(grows[2], Grow::default());
    assert_eq!(
        grows[3].value, 0,
        "a dropdown's height follows its shown option"
    );
    assert_eq!(grows[3].label, 0);
    let options = measure_options(Arc::clone(&registry), &layout, &rows, &labels);
    assert_eq!(&*options[2], &[0, 0][..], "short options add nothing");
    assert_eq!(
        &*options[3],
        &[0, LINE_CELLS][..],
        "only the long option wraps"
    );
    assert!(options[1].is_empty(), "a toggle has no options");
    assert_eq!(grows[4].label, LINE_CELLS);
    assert_eq!(grows[4].value, 0);
}

#[test]
fn a_hint_of_many_lines_lengthens_its_toggle() {
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let theme = theme().settings();
    let layout = SettingsLayout::new(420.0, 720.0, &theme);
    let warning = "This setting has known issues on your platform. If you run into problems, adjust it outside of the game and keep this disabled for now.";
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        groups: vec!["G".to_owned()],
        rows: vec![RowLabels {
            label: "Raw".into(),
            hint: format!("Raw movement.\n{warning}"),
            ..RowLabels::default()
        }],
        ..SettingsLabels::default()
    };
    let grows = measure_rows(registry, &layout, &[toggle()], &labels);
    assert!(grows[0].hint >= LINE_CELLS, "{:?}", grows[0]);
}

#[test]
fn the_groups_rise_into_place_one_after_another_as_the_panel_opens() {
    let rows = [slider(), slider()];
    let s = SettingsScreen::new(&rows, 1);
    let labels = [("A", &[][..]), ("B", &[][..])];
    let mut view = view_of(&rows, theme(), &labels);
    let snap = s.snapshot();
    let first = push(&mut view, &snap, 1000 * MS);
    // The wave waits for a part of the panel to come in.
    let lead = Theme::ns(theme().settings_panel_ms) / 4;
    let mid = push(&mut view, &snap, 1000 * MS + lead + 100 * MS);
    let done = run(
        &mut view,
        &snap,
        1000 * MS + lead + 200 * MS,
        1000 * MS + 1500 * MS,
    );
    let settled = run(
        &mut view,
        &snap,
        1000 * MS + 1600 * MS,
        1000 * MS + 2500 * MS,
    );
    assert!(height_sum(&first) > height_sum(&mid), "rising");
    assert!(height_sum(&mid) > height_sum(&settled), "still rising");
    assert!((height_sum(&done) - height_sum(&settled)).abs() < height_sum(&settled) * 1e-3);
    // The whole sequence ends within the budget of the storyboard.
    let t = theme();
    let total = t.settings_wave_ms + view::WAVE_GROUPS as f32 * t.settings_wave_stagger_ms;
    assert!(total <= 750.0, "{total} ms");
}

#[test]
fn reduced_animations_only_fade_the_groups_and_off_shows_them_at_once() {
    let rows = [slider()];
    let s = SettingsScreen::new(&rows, 1);
    let labels = [("A", &[][..])];
    let mut full = view_of(&rows, theme(), &labels);
    let snap = s.snapshot();
    let f0 = push(&mut full, &snap, 1000 * MS);
    let f1 = run(&mut full, &snap, 1100 * MS, 3000 * MS);
    assert!(height_sum(&f0) != height_sum(&f1), "full: the groups rise");
    let reduced = theme().with_animations(Animations::Reduced, 1.0);
    let mut view = view_of(&rows, reduced, &labels);
    let r0 = push(&mut view, &snap, 1000 * MS);
    let r1 = run(&mut view, &snap, 1100 * MS, 3000 * MS);
    assert_eq!(height_sum(&r0), height_sum(&r1), "reduced: no rise");
    let off = theme().with_animations(Animations::Off, 1.0);
    let mut view = view_of(&rows, off, &labels);
    let (o0, o1) = (
        push(&mut view, &snap, 1000 * MS),
        push(&mut view, &snap, 1000 * MS + 5_000),
    );
    assert_eq!(height_sum(&o0), height_sum(&o1), "off: in place at once");
}

#[test]
fn the_pointed_row_gets_a_flat_band_across_the_whole_card() {
    let rows = [slider(), slider()];
    let mut s = SettingsScreen::new(&rows, 1);
    let l = panel_layout();
    let labels = [("A", &[][..]), ("B", &[][..])];
    let mut view = view_of(&rows, theme(), &labels);
    // Point at the second row.
    let row = l.row_cells(s.slot(1), FIELD_CELLS);
    s.input(
        SettingsInput::PointerMove {
            x: row.x + row.width / 2.0,
            y: row.y + row.height / 2.0,
        },
        &l,
    );
    view.disable_wave();
    let t0 = 5000 * MS;
    let _ = push(&mut view, &s.snapshot(), t0);
    let shapes = run(&mut view, &s.snapshot(), t0 + 100 * MS, t0 + 700 * MS);
    let content = panel_layout().content();
    // A quad as wide as the card with a faint white wash: the band.
    let band = shapes.vertices().as_chunks::<4>().0.iter().any(|quad| {
        let (min, max) = quad.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
            (lo.min(v.position[0]), hi.max(v.position[0]))
        });
        (min - content.x).abs() < 1.0
            && (max - (content.x + content.width)).abs() < 1.0
            && quad[0].colour[3] > 0.02
            && quad[0].colour[3] < 0.06
    });
    assert!(band, "a flat band flush with the card");
}

#[test]
fn the_band_fades_in_instead_of_appearing() {
    let rows = [slider()];
    let mut s = SettingsScreen::new(&rows, 1);
    let l = panel_layout();
    let labels = [("A", &[][..])];
    let mut view = view_of(&rows, theme(), &labels);
    let row = l.row_cells(s.slot(0), FIELD_CELLS);
    s.input(
        SettingsInput::PointerMove {
            x: row.x + 10.0,
            y: row.y + row.height / 2.0,
        },
        &l,
    );
    let alpha_sum =
        |shapes: &ShapeBatch| -> f32 { shapes.vertices().iter().map(|v| v.colour[3]).sum() };
    view.disable_wave();
    let t0 = 5000 * MS;
    let start = alpha_sum(&push(&mut view, &s.snapshot(), t0));
    let mid = alpha_sum(&push(&mut view, &s.snapshot(), t0 + 40 * MS));
    let end = alpha_sum(&run(&mut view, &s.snapshot(), t0 + 140 * MS, t0 + 800 * MS));
    assert!(start < mid && mid < end, "{start} {mid} {end}");
}

#[test]
fn the_page_slides_in_over_the_list_and_back() {
    let page = |group, alt| RowSpec {
        section: PAGE_SECTION,
        kind: RowKind::Bind {
            value: KeyValue::Key(4),
            alt,
        },
        restart_required: false,
        group,
    };
    let rows = [spec(RowKind::Nav), slider(), page(0, false), page(0, true)];
    let mut s = SettingsScreen::new(&rows, 1);
    let labels = [
        ("Keys", &[][..]),
        ("A", &[][..]),
        ("L", &[][..]),
        ("L2", &[][..]),
    ];
    let mut view = view_of(&rows, theme(), &labels);
    view.disable_wave();
    let mut at = 10_000 * MS;
    let settle = |view: &mut SettingsView, s: &SettingsScreen, at: &mut u64| {
        for _ in 0..10 {
            *at += 100 * MS;
            push(view, &s.snapshot(), *at);
        }
    };
    settle(&mut view, &s, &mut at);
    let list_only = push(&mut view, &s.snapshot(), at + 50 * MS).len();
    s.open_page();
    at += 100 * MS;
    let start = push(&mut view, &s.snapshot(), at).len();
    let mid = push(&mut view, &s.snapshot(), at + 100 * MS).len();
    let end = run(&mut view, &s.snapshot(), at + 200 * MS, at + 600 * MS).len();
    // The list that goes out and the page that comes in are both drawn; then only the page.
    assert!(start > end && mid > end, "{start} {mid} {end}");
    let _ = list_only;
    // And back.
    settle(&mut view, &s, &mut at);
    s.close_page();
    at += 100 * MS;
    let back_start = push(&mut view, &s.snapshot(), at).len();
    let back_end = run(&mut view, &s.snapshot(), at + 100 * MS, at + 600 * MS).len();
    assert!(back_start > back_end, "{back_start} {back_end}");
    // With the animations off the page is there at once.
    let off = theme().with_animations(Animations::Off, 1.0);
    let mut view = view_of(&rows, off, &labels);
    view.disable_wave();
    let mut s = SettingsScreen::new(&rows, 1);
    let mut at = 10_000 * MS;
    settle(&mut view, &s, &mut at);
    s.open_page();
    at += 100 * MS;
    let first = push(&mut view, &s.snapshot(), at).len();
    let later = run(&mut view, &s.snapshot(), at + 100 * MS, at + 600 * MS).len();
    assert_eq!(first, later);
}

#[test]
fn the_strips_marker_slides_to_the_section_instead_of_appearing_there() {
    let rows = [
        RowSpec {
            section: 1,
            ..slider()
        },
        slider(),
    ];
    let mut s = SettingsScreen::new(&rows, 2);
    let labels = SettingsLabels {
        sections: vec!["A".to_owned(), "B".to_owned()],
        groups: vec!["G".to_owned()],
        rows: vec![RowLabels::default(); 2],
        ..SettingsLabels::default()
    };
    let mut view = SettingsView::new(
        Arc::new(slam_text::FontRegistry::with_builtin()),
        theme(),
        &rows,
        &labels,
    );
    view.disable_wave();
    let mark_y = |shapes: &ShapeBatch, x: f32| -> Option<f32> {
        // The accent marker is a thin quad at the strip's edge.
        shapes
            .vertices()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|q| q[0].position[0] <= x + 1.0 && q[2].position[0] - q[0].position[0] < 6.0)
            .filter(|q| q[0].colour[3] > 0.9)
            .map(|q| q[0].position[1])
            .next()
    };
    let t0 = 5000 * MS;
    let first = push(&mut view, &s.snapshot(), t0);
    let rest = mark_y(&first, 1.0).expect("a marker");
    s.input(SettingsInput::NextSection, &layout());
    let mut snap = s.snapshot();
    snap.section = 1;
    let _ = push(&mut view, &snap, t0 + 20 * MS);
    let mid = mark_y(&push(&mut view, &snap, t0 + 70 * MS), 1.0).expect("a marker");
    let mid2 = mark_y(&push(&mut view, &snap, t0 + 140 * MS), 1.0).expect("a marker");
    let end = mark_y(&run(&mut view, &snap, t0 + 240 * MS, t0 + 2000 * MS), 1.0).expect("a marker");
    assert!(rest < end, "it moved down to the section's icon");
    assert!(
        mid > rest && mid2 > mid && mid2 < end,
        "{rest} {mid} {mid2} {end}"
    );
}

#[test]
fn the_wave_goes_down_the_list_by_where_the_groups_stand_not_by_their_rows_order() {
    // The first row belongs to the second section: it stands below the others.
    let mut late = slider();
    late.section = 1;
    let mut second = slider();
    second.group = 1;
    let rows = [late, slider(), second];
    let s = SettingsScreen::new(&rows, 2);
    let labels = [("A", &[][..]), ("B", &[][..]), ("C", &[][..])];
    let view = view_of(&rows, theme(), &labels);
    let ranks = view.wave_ranks(&s.snapshot(), &panel_layout());
    // In rows' order the groups are: the second section's, the first's, the first's second.
    assert_eq!(&ranks[..3], &[2, 0, 1]);
}

#[test]
fn only_the_groups_in_view_wait_for_their_turn_and_the_wave_ends_in_time() {
    let rows: Vec<RowSpec> = (0..30)
        .map(|g| RowSpec {
            group: g,
            ..slider()
        })
        .collect();
    let s = SettingsScreen::new(&rows, 1);
    let labels: Vec<(&str, &[&str])> = rows.iter().map(|_| ("A", &[][..])).collect();
    let view = view_of(&rows, theme(), &labels);
    let ranks = view.wave_ranks(&s.snapshot(), &panel_layout());
    let shown: Vec<u8> = ranks.iter().copied().filter(|r| *r > 0).collect();
    // A card above another never starts after it; the ones past the fold have no delay.
    assert!(ranks[..30].windows(2).all(|w| w[0] <= w[1] || w[1] == 0));
    assert!(!shown.is_empty());
    assert_eq!(ranks[29], 0, "a group below the fold has no delay");
    let t = theme();
    let last = f32::from(*ranks.iter().max().unwrap()).min(view::WAVE_GROUPS as f32);
    let total = t.settings_wave_ms + last * t.settings_wave_stagger_ms;
    assert!(total <= 750.0, "{total} ms");
    let cap = t.settings_wave_ms + view::WAVE_GROUPS as f32 * t.settings_wave_stagger_ms;
    assert!(cap <= 750.0, "{cap} ms");
}

#[test]
fn the_dot_and_marks_follow_the_names_last_line_not_the_middle_of_a_wrapped_name() {
    let rows = [toggle(), toggle()];
    let short = "Raw";
    let long =
        "Minimise the game when switching to another application with a very long name that wraps";
    let labels = [(short, &[][..]), (long, &[][..])];
    let mut view = view_of(&rows, theme(), &labels);
    let l = panel_layout();
    view.lay_out_for_panel(1280.0, 720.0);
    let s = SettingsScreen::new(&rows, 1);
    let grows = Grow {
        label: LINE_CELLS,
        ..Grow::default()
    };
    let one = view.row_boxes(&l, 0, s.slot(0), false, false, Grow::default());
    let two = view.row_boxes(&l, 1, s.slot(1), false, false, grows);
    let middle = |b: &view::RowBoxes| b.label.y + b.label.height / 2.0;
    assert!((one.line_cy - middle(&one)).abs() < 1.0, "a one-line name");
    assert!(
        two.line_cy > middle(&two) + 1.0,
        "a wrapped name: {} vs {}",
        two.line_cy,
        middle(&two)
    );
    assert!(two.line_cy < two.label.y + two.label.height);
}

/// The result counts on the strip's icons pop in when a search starts, bump when a count
/// changes and fade out when it ends (ADR-0210), by the theme's duration.
#[test]
fn the_strip_badges_pop_in_bump_and_fade_out() {
    let rows = [slider(), slider(), slider()];
    let mut s = SettingsScreen::new(&rows, 1);
    s.set_search_texts(Arc::from(
        ["hit volume", "hit sound", "other"]
            .iter()
            .map(|t| Box::<str>::from(*t))
            .collect::<Vec<_>>(),
    ));
    let labels = SettingsLabels {
        sections: vec!["A".to_owned()],
        results: (0..=MAX_ROWS).map(|n| format!("{n}")).collect(),
        ..SettingsLabels::default()
    };
    let mut view = SettingsView::new(
        Arc::new(slam_text::FontRegistry::with_builtin()),
        theme(),
        &rows,
        &labels,
    );
    let ms = 1_000_000;
    let shapes = |view: &mut SettingsView, s: &SettingsScreen, at: u64| {
        push(view, &s.snapshot(), at * ms).len()
    };
    let idle = shapes(&mut view, &s, 1000);
    for c in "hit".chars() {
        s.input(SettingsInput::Type(c), &layout());
    }
    // The frame the search starts on: the badge has not begun to show.
    let start = shapes(&mut view, &s, 2000);
    let popping = shapes(&mut view, &s, 2060);
    let done = shapes(&mut view, &s, 2600);
    assert_eq!(popping, done, "the badge is drawn from its first moments");
    assert_eq!(done, start + 1, "and is one pill more");
    // The count changes: the badge stays, bumping, with the same shapes.
    s.input(SettingsInput::Type('x'), &layout());
    let after = shapes(&mut view, &s, 3000);
    let bumping = shapes(&mut view, &s, 3050);
    assert_eq!(bumping, after);
    // The search ends: the badge fades out, then goes.
    for _ in 0..5 {
        s.input(SettingsInput::Erase, &layout());
    }
    let fading = shapes(&mut view, &s, 4000);
    let fading = shapes(&mut view, &s, 4060).max(fading);
    let gone = shapes(&mut view, &s, 4800);
    assert!(fading >= gone, "{fading} {gone}");
    assert_eq!(gone, idle, "nothing of the badge is left");
}

/// With the animations off the badge is there at once, whole; reduced, it fades without
/// growing.
#[test]
fn the_strip_badges_have_no_pop_when_reduced_or_off() {
    use crate::theme::Animations;
    let base = Theme::new(crate::theme::ColourScheme::default(), 1.0);
    let reduced = base.with_animations(Animations::Reduced, 1.0);
    assert_eq!(reduced.settings_badge_from, 1.0);
    assert_eq!(reduced.settings_badge_bump, 0.0);
    let off = base.with_animations(Animations::Off, 1.0);
    assert!(off.settings_badge_ms < 0.01);
    assert!(base.settings_badge_from < 1.0);
}

/// Where the cards are and how opaque: the vertices of the shapes in the cards' colour, as
/// (the sum of their y, the sum of their opacity).
fn cards(shapes: &ShapeBatch, theme: &Theme) -> (f32, f32) {
    let colour = theme.settings().bg[1];
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    shapes
        .vertices()
        .iter()
        .filter(|v| {
            near(v.colour[0], colour.r)
                && near(v.colour[1], colour.g)
                && near(v.colour[2], colour.b)
        })
        .fold((0.0, 0.0), |(y, a), v| (y + v.position[1], a + v.colour[3]))
}

/// A panel with two rows, opened and settled, whose search then brings them into results.
fn searched(theme: Theme) -> (SettingsView, SettingsSnapshot) {
    let rows = [slider(), slider()];
    let mut s = SettingsScreen::new(&rows, 1);
    s.set_search_texts(Arc::from([
        Box::<str>::from("volume"),
        Box::<str>::from("music"),
    ]));
    let labels = [("Volume", &[][..]), ("Music", &[][..])];
    let mut view = view_of(&rows, theme, &labels);
    let before = s.snapshot();
    run(&mut view, &before, 1000 * MS, 4000 * MS);
    s.input(SettingsInput::Type('v'), &layout());
    (view, s.snapshot())
}

const START: u64 = 4100 * MS;

#[test]
fn rows_that_a_search_brings_in_fade_in_and_rise_shortly() {
    let t = theme();
    let (mut view, after) = searched(t);
    let first = cards(&push(&mut view, &after, START), &t);
    let mid = cards(&push(&mut view, &after, START + 60 * MS), &t);
    let end = cards(&push(&mut view, &after, START + 160 * MS), &t);
    let settled = cards(
        &run(&mut view, &after, START + 260 * MS, START + 1000 * MS),
        &t,
    );
    assert!(
        first.1 < mid.1 && mid.1 < end.1,
        "fading in: {first:?} {mid:?} {end:?}"
    );
    assert!(
        first.0 > mid.0 && mid.0 > end.0,
        "rising: {first:?} {mid:?} {end:?}"
    );
    // Done within the token's length, with no layout jump after it.
    assert!(
        (end.1 - settled.1).abs() < 1e-3 * settled.1,
        "{end:?} {settled:?}"
    );
    assert!(
        (end.0 - settled.0).abs() < 1e-3 * settled.0,
        "{end:?} {settled:?}"
    );
    assert!(
        t.settings_results_ms <= 150.0,
        "{} ms",
        t.settings_results_ms
    );
}

#[test]
fn the_results_fade_follows_the_animation_speed_and_mode() {
    // Twice as fast: over at 70 ms.
    let fast = theme().with_animations(Animations::Full, 2.0);
    let (mut view, after) = searched(fast);
    push(&mut view, &after, START);
    let at_70 = cards(&push(&mut view, &after, START + 70 * MS), &fast);
    let settled = cards(
        &run(&mut view, &after, START + 170 * MS, START + 1000 * MS),
        &fast,
    );
    assert!(
        (at_70.1 - settled.1).abs() < 1e-3 * settled.1,
        "{at_70:?} {settled:?}"
    );
}

// Each mode in its own test: three panels in one frame overflow a test thread's stack on
// Windows (the screen's rows are inline arrays).
#[test]
fn the_results_fade_only_fades_with_reduced_animations() {
    // Reduced: a fade only, no rise.
    let reduced = theme().with_animations(Animations::Reduced, 1.0);
    let (mut view, after) = searched(reduced);
    let first = cards(&push(&mut view, &after, START), &reduced);
    let settled = cards(
        &run(&mut view, &after, START + 100 * MS, START + 1000 * MS),
        &reduced,
    );
    assert!(first.1 < settled.1, "fades");
    assert!((first.0 - settled.0).abs() < 1e-3 * settled.0, "no rise");
}

#[test]
fn the_results_are_in_place_at_once_without_animations() {
    // Off: in place at once.
    let off = theme().with_animations(Animations::Off, 1.0);
    let (mut view, after) = searched(off);
    let first = cards(&push(&mut view, &after, START), &off);
    let later = cards(&push(&mut view, &after, START + 5_000), &off);
    assert!((first.1 - later.1).abs() < 1e-3 * later.1);
    assert!((first.0 - later.0).abs() < 1e-3 * later.0);
}

#[test]
fn rows_that_stay_in_the_results_do_not_fade_again() {
    let t = theme();
    let rows = [slider(), slider()];
    let mut s = SettingsScreen::new(&rows, 1);
    s.set_search_texts(Arc::from([
        Box::<str>::from("volume"),
        Box::<str>::from("music"),
    ]));
    let labels = [("Volume", &[][..]), ("Music", &[][..])];
    let mut view = view_of(&rows, t, &labels);
    run(&mut view, &s.snapshot(), 1000 * MS, 4000 * MS);
    s.input(SettingsInput::Type('v'), &layout());
    run(&mut view, &s.snapshot(), START, START + 1000 * MS);
    // A second letter that keeps the same results: nothing comes in again.
    s.input(SettingsInput::Type('o'), &layout());
    let settled = cards(
        &run(
            &mut view,
            &s.snapshot(),
            START + 1000 * MS,
            START + 1100 * MS,
        ),
        &t,
    );
    let next = cards(&push(&mut view, &s.snapshot(), START + 1200 * MS), &t);
    assert!(
        (next.1 - settled.1).abs() < 1e-3 * settled.1,
        "{next:?} {settled:?}"
    );
    assert!(
        (next.0 - settled.0).abs() < 1e-3 * settled.0,
        "{next:?} {settled:?}"
    );
}

#[test]
fn the_head_shadow_fades_once_from_the_search_field_to_the_list() {
    let rows = vec![slider(); 30];
    let labels: Vec<(&str, &[&str])> = vec![("Row", &[]); 30];
    let mut snap = SettingsScreen::new(&rows, 1).snapshot();
    let near = |a: f32, b: f32| (a - b).abs() < 0.001;
    for scale in [1.0, 1.25] {
        let theme = Theme::new(Default::default(), scale).with_animations(Animations::Off, 1.0);
        let l = SettingsLayout::new(1280.0, 720.0, &theme.settings());
        let mut view = view_of(&rows, theme, &labels);

        snap.scroll = 0.0;
        let (top, layers) = push_split(&mut view, &snap, 0, 0.0);
        assert!(head_shadows(&top, layers).next().is_none());
        let search_bottom = l.search().y + l.search().height;
        let gap_above = l.search().y - (l.subtitle.y + l.subtitle.height);
        assert!(gap_above > 0.0);
        assert!(near(layers.clip.y - search_bottom, gap_above));

        snap.scroll = 3.0;
        let (scrolled, layers) = push_split(&mut view, &snap, 16 * MS, 0.0);
        let mut shadows = head_shadows(&scrolled, layers);
        let quad = shadows.next().expect("shadow below the search field");
        assert!(shadows.next().is_none(), "one gradient across the list");
        let corner = &quad[0];
        let x = corner.position[0] - corner.local[0] - corner.half_size[0];
        let y = corner.position[1] - corner.local[1] - corner.half_size[1];
        assert!(near(x, layers.clip.x));
        assert!(near(y, search_bottom));
        assert!(near(2.0 * corner.half_size[0], layers.clip.width));
        assert!(2.0 * corner.half_size[1] <= layers.clip.height + gap_above + 0.001);
        assert!(quad[3].colour[3] <= 0.0);

        snap.scroll = 1.5;
        let (partial, layers) = push_split(&mut view, &snap, 32 * MS, 0.0);
        let partial = head_shadows(&partial, layers).next().unwrap();
        assert!(near(partial[0].colour[3], 0.5 * quad[0].colour[3]));
    }
}

fn head_shadows(
    shapes: &ShapeBatch,
    layers: PanelLayers,
) -> impl Iterator<Item = &[ShapeVertex; 4]> {
    shapes.vertices()[layers.over.0 as usize * 4..]
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|quad| quad[0].colour[3] > quad[3].colour[3])
}

#[test]
fn the_head_shadow_slides_out_with_the_panel_and_leaves_nothing_behind() {
    // A long list scrolled down, so that the shadow under the head shows.
    let rows = vec![slider(); 30];
    let mut s = SettingsScreen::new(&rows, 1);
    let l = layout();
    s.tick(0, &l);
    s.input(SettingsInput::Scroll { lines: 30.0 }, &l);
    for step in 1..40 {
        s.tick(step * 16 * MS, &l);
    }
    let snap = s.snapshot();
    assert!(snap.scroll > 1.0, "scrolled: {}", snap.scroll);
    let labels: Vec<(&str, &[&str])> = vec![("Row", &[]); 30];
    let mut view = view_of(&rows, theme(), &labels);
    run(&mut view, &snap, 1000 * MS, 3000 * MS);
    let (open, open_layers) = push_split(&mut view, &snap, 3100 * MS, 0.0);
    let right = |shapes: &ShapeBatch| {
        shapes
            .vertices()
            .iter()
            .map(|v| v.position[0])
            .fold(f32::MIN, f32::max)
    };
    let panel_right = right(&open);
    // Half way out, nothing reaches past where the panel's edge has got to.
    let (half, half_layers) = push_split(&mut view, &snap, 3200 * MS, -0.5);
    assert!(
        right(&half) <= panel_right * 0.5 + 2.0,
        "half out: {} of {panel_right}",
        right(&half)
    );
    let open_shadow = head_shadows(&open, open_layers).next().unwrap();
    let half_shadow = head_shadows(&half, half_layers).next().unwrap();
    let moved = half_shadow[1].position[0] - open_shadow[1].position[0];
    assert!((moved - (half_layers.clip.x - open_layers.clip.x)).abs() < 0.001);
    assert!((half_layers.clip.x + half_layers.clip.width - 640.0).abs() < 0.001);
    assert!((half_shadow[0].colour[3] - 0.5 * open_shadow[0].colour[3]).abs() < 0.001);
    // Out: nothing is left on the screen.
    let (out, layers) = push_split(&mut view, &snap, 3300 * MS, -1.0);
    assert!(right(&out) <= 2.0, "closed: {}", right(&out));
    assert!(head_shadows(&out, layers).next().is_none());
}

/// How many corners are drawn in the faint wash of a pointed row.
fn band_corners(shapes: &ShapeBatch) -> usize {
    shapes
        .vertices()
        .iter()
        .filter(|v| (v.colour[3] - 0.035).abs() < 1e-4)
        .count()
}

#[test]
fn a_row_keeps_its_hover_band_while_the_pointer_is_on_its_reset_pill() {
    let rows = [slider(), slider()];
    let mut s = SettingsScreen::new(&rows, 1);
    s.set_changed(0, true);
    let l = panel_layout();
    s.tick(0, &l);
    let labels = [("Volume", &[][..]), ("Music", &[][..])];
    let mut view = view_of(&rows, theme(), &labels);
    run(&mut view, &s.snapshot(), 1000 * MS, 3000 * MS);
    let scrolled = l.scrolled(s.shown_scroll());
    let row = scrolled.row_cells(s.slot(0), s.cells(0));
    // On the row: the band shows.
    s.input(
        SettingsInput::PointerMove {
            x: row.x + row.width / 2.0,
            y: row.y + row.height / 2.0,
        },
        &l,
    );
    assert!(s.snapshot().reset_open, "the pill is out");
    let on_row = band_corners(&run(&mut view, &s.snapshot(), 3000 * MS, 3600 * MS));
    assert!(on_row > 0, "the row is washed");
    // On the pill, in the gutter beside the row: still washed.
    let pill = scrolled.reset_pill(s.slot(0), s.cells(0));
    s.input(
        SettingsInput::PointerMove {
            x: pill.x + pill.width / 2.0,
            y: pill.y + pill.height / 2.0,
        },
        &l,
    );
    assert!(s.snapshot().reset_open && s.snapshot().reset_row == Some(0));
    let on_pill = band_corners(&run(&mut view, &s.snapshot(), 3600 * MS, 4200 * MS));
    assert_eq!(on_pill, on_row, "the row keeps its band under the pill");
    // Off both: it fades away.
    s.input(SettingsInput::PointerMove { x: 5.0, y: 5.0 }, &l);
    let off = band_corners(&run(&mut view, &s.snapshot(), 4200 * MS, 4800 * MS));
    assert_eq!(off, 0, "the band is gone");
}

/// The first quad (by index in the batch) drawn in `colour`, an opaque or faint panel fill.
fn first_quad_of(shapes: &ShapeBatch, colour: slam_render::Color) -> Option<usize> {
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    shapes.vertices().chunks(4).position(|q| {
        near(q[0].colour[0], colour.r)
            && near(q[0].colour[1], colour.g)
            && near(q[0].colour[2], colour.b)
            && near(q[0].colour[3], colour.a)
    })
}

#[test]
fn an_open_dropdown_list_is_drawn_over_the_list_layer_not_in_it() {
    let rows = [slider(), dropdown(4), slider()];
    let mut s = SettingsScreen::new(&rows, 1);
    let l = panel_layout();
    s.tick(0, &l);
    s.input(SettingsInput::Down, &l);
    s.input(SettingsInput::Activate, &l);
    let snap = s.snapshot();
    let labels = [
        ("A", &[][..]),
        ("Choice", &["One", "Two", "Three", "Four"][..]),
        ("C", &[][..]),
    ];
    let mut view = view_of(&rows, theme(), &labels);
    run(&mut view, &snap, 1000 * MS, 3000 * MS);
    let (shapes, layers) = push_split(&mut view, &snap, 3100 * MS, 0.0);
    let popup = theme().settings().widget_popup_fill;
    let popup = slam_render::Color { a: 1.0, ..popup };
    let at = first_quad_of(&shapes, popup).expect("the popup is drawn");
    // Over the list's rows, not clipped with them: its body and its shadow are in the layer
    // the application draws unclipped.
    assert!(
        at as u32 >= layers.over.0,
        "the popup is quad {at}, the layer over the list starts at {}",
        layers.over.0
    );
    // The list's own layer holds no quad of the popup's colour.
    let list_quads = &shapes.vertices()[layers.list.0 as usize * 4..layers.over.0 as usize * 4];
    assert!(
        !list_quads.iter().any(|v| (v.colour[3] - 1.0).abs() < 1e-3
            && (v.colour[0] - popup.r).abs() < 1e-3
            && (v.colour[1] - popup.g).abs() < 1e-3),
        "no popup body in the clipped layer"
    );
}

/// Shapes and texts of one frame of `snapshot` at `now_ns`.
fn push_both(
    view: &mut SettingsView,
    snapshot: &SettingsSnapshot,
    now_ns: u64,
) -> (ShapeBatch, SpriteBatch) {
    use slam_render::atlas::{AtlasRegion, UvRect};
    use slam_render::hal::Origin;
    use slam_render::textures::TextureId;
    use slam_text::{GlyphAtlasConfig, glyph_atlas};
    let limits = slam_render::Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let registry = Arc::new(slam_text::FontRegistry::with_builtin());
    let mut glyphs = glyph_atlas(registry, &GlyphAtlasConfig::new(limits)).unwrap();
    let white = AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: slam_render::Extent::new(1, 1),
        uv: UvRect::FULL,
    };
    let mut shapes = ShapeBatch::with_capacity(4096);
    let mut text = SpriteBatch::with_capacity(4096);
    view.push(
        &mut shapes,
        &mut text,
        &mut glyphs,
        1280.0,
        720.0,
        snapshot,
        crate::screen::Pose::SHOWN,
        white,
        now_ns,
    );
    (shapes, text)
}

#[test]
fn a_pinned_rows_give_moves_the_whole_row_as_one_about_its_centre() {
    let rows = [toggle(), toggle(), toggle()];
    let labels: [(&str, &[&str]); 3] = [("One", &[]), ("Two", &[]), ("Three", &[])];
    let mut screen = SettingsScreen::new(&rows, 1);
    let l = layout();
    // The pinned row has the keyboard's focus: its band is part of what gives.
    screen.input(SettingsInput::Down, &l);
    assert_eq!(screen.focus(), 1);
    screen.tick(0, &l);
    let theme = theme();
    let duration = Theme::ns(theme.control_slide_ms * 1.5);
    // The deepest point of the give, a third of the way in.
    let now = (duration as f32 * 0.34) as u64;
    let frame = |feedback: Option<(usize, u64)>| {
        let mut view = view_of(&rows, theme, &labels);
        view.disable_wave();
        let mut snapshot = screen.snapshot();
        snapshot.pin_feedback = feedback;
        push_both(&mut view, &snapshot, now)
    };
    let (rest_shapes, rest_text) = frame(None);
    let (given_shapes, given_text) = frame(Some((1, 0)));
    assert_eq!(rest_shapes.len(), given_shapes.len());
    assert_eq!(rest_text.len(), given_text.len());
    let size = 1.0 - 0.07;

    // What moved: the shapes' and texts' corners of the pinned row, nothing else.
    let moved_shapes: Vec<usize> = (0..rest_shapes.vertices().len())
        .filter(|&i| rest_shapes.vertices()[i].position != given_shapes.vertices()[i].position)
        .collect();
    let moved_text: Vec<usize> = (0..rest_text.vertices().len())
        .filter(|&i| rest_text.vertices()[i].position != given_text.vertices()[i].position)
        .collect();
    // (The texts are there once the glyphs are uploaded; here only the shapes are.)
    assert!(moved_shapes.len() >= 8, "the row's band and control move");
    // Contiguous: one row's drawing.
    for moved in [&moved_shapes, &moved_text] {
        assert!(
            moved.windows(2).all(|w| w[1] == w[0] + 1),
            "one run of corners"
        );
    }
    // The first row's shapes stayed.
    assert!(moved_shapes[0] > 0);
    // One transform: p' = c + size * (p - c) for one c, shapes and texts alike.
    let mut centres = Vec::new();
    let pairs = moved_shapes
        .iter()
        .map(|&i| {
            (
                rest_shapes.vertices()[i].position,
                given_shapes.vertices()[i].position,
            )
        })
        .chain(moved_text.iter().map(|&i| {
            (
                rest_text.vertices()[i].position,
                given_text.vertices()[i].position,
            )
        }));
    for (before, after) in pairs {
        centres.push([0, 1].map(|k| (after[k] - size * before[k]) / (1.0 - size)));
    }
    let first = centres[0];
    for centre in &centres {
        assert!(
            (centre[0] - first[0]).abs() < 0.05 && (centre[1] - first[1]).abs() < 0.05,
            "{centre:?} vs {first:?}"
        );
    }
}
