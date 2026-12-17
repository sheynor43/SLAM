//! Free placement, the grid and the eased motion of the bar's items (ADR-0235).

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::hal::Origin;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_text::{FontRegistry, GlyphAtlasConfig, glyph_atlas};

use super::free::resolve;
use super::*;
use crate::settings_screen::{RowKind, RowLabels, RowSpec, SettingsLabels, SettingsView};

const H: f32 = 720.0;
const GRID: f32 = 16.0;

fn theme() -> Theme {
    Theme {
        pinned_style: PinnedStyle::Icons,
        toolbar_player: ToolbarPlayer::Pill,
        ..Theme::default()
    }
}

fn layout(width: f32) -> ToolbarLayout {
    ToolbarLayout::new(width, H, &theme(), 2).with_player_text([110.0, 60.0])
}

fn items(layout: &ToolbarLayout) -> Vec<(Target, Rect)> {
    (0..ITEM_COUNT)
        .filter_map(|i| layout.item(item_at(i)).map(|rect| (item_at(i), rect)))
        .collect()
}

fn assert_clear(layout: &ToolbarLayout) {
    let all = items(layout);
    for (i, (a, ra)) in all.iter().enumerate() {
        assert!(ra.x >= layout.bar.x - 0.01, "{a:?} left of the bar");
        assert!(
            ra.x + ra.width <= layout.bar.x + layout.bar.width + 0.01,
            "{a:?} right of the bar"
        );
        for (b, rb) in &all[i + 1..] {
            assert!(
                ra.x + ra.width <= rb.x + 0.01 || rb.x + rb.width <= ra.x + 0.01,
                "{a:?} {ra:?} overlaps {b:?} {rb:?}"
            );
        }
    }
}

/// Drops `item` with its left edge at `x`, as the shell does.
fn dropped(layout: &ToolbarLayout, item: Target, x: f32, grid: Option<f32>) -> ToolbarLayout {
    let positions = layout.drop_positions(item, x, grid).unwrap();
    layout.with_positions(positions)
}

#[test]
fn resolving_moves_overlaps_to_the_nearest_side_and_stays_in_the_bar() {
    // Three items of 10 and a dropped one in the middle of the second.
    let mut xs = [0.0, 20.0, 24.0, 60.0];
    let ws = [10.0, 10.0, 10.0, 10.0];
    resolve(&mut xs, &ws, Some(2), 0.0, 100.0, 2.0);
    assert_eq!(xs[2], 24.0);
    assert!(xs[1] + 10.0 + 2.0 <= xs[2], "the one to the left gives way");
    assert!(xs[3] >= 24.0 + 10.0 + 2.0 || xs[3] == 60.0);
    // Pushed past an edge it is clamped, and the others squeeze in.
    let ws = [10.0, 10.0, 10.0];
    let mut dropped = [0.0, 10.0, 500.0];
    resolve(&mut dropped, &ws, Some(2), 0.0, 100.0, 2.0);
    assert_eq!(dropped[2], 90.0);
    // The same input gives the same output.
    let mut again = [0.0, 10.0, 500.0];
    resolve(&mut again, &ws, Some(2), 0.0, 100.0, 2.0);
    assert_eq!(dropped, again);
}

#[test]
fn every_kind_of_item_moves_where_it_is_dropped_without_grid() {
    let base = layout(1280.0);
    let target = base.bar.x + base.bar.width * 0.62;
    for item in [
        Target::Settings,
        Target::Home,
        Target::Pin(0),
        Target::Pin(1),
        Target::Clock,
        Target::Notifications,
        Target::Player,
    ] {
        let moved = dropped(&base, item, target, None);
        let rect = moved.item(item).unwrap();
        assert!(
            (rect.x - target).abs() < 0.5,
            "{item:?} at {} not {target}",
            rect.x
        );
        assert_clear(&moved);
        // The size is the same wherever it stands.
        assert_eq!(rect.width, base.item(item).unwrap().width);
    }
}

#[test]
fn a_drop_on_a_neighbour_takes_its_place_and_the_neighbour_gives_way() {
    let base = layout(1280.0);
    let home = base.home;
    // Settings dropped on the home button: home gives way to the nearest free side.
    let moved = dropped(&base, Target::Settings, home.x + 1.0, None);
    assert!((moved.settings.x - (home.x + 1.0)).abs() < 0.5);
    assert_clear(&moved);
    assert!(
        moved.home.x != home.x,
        "the overlapped neighbour moved off its place"
    );
    // Dropped past the bar's ends an item stays in it.
    for x in [-500.0, 9000.0] {
        let moved = dropped(&base, Target::Clock, x, None);
        assert_clear(&moved);
    }
}

#[test]
fn the_grid_snaps_to_steps_from_the_anchor_and_off_it_the_drop_is_exact() {
    let base = layout(1280.0);
    let x = base.bar.x + 200.0 + 3.0;
    let snapped = base.drop_positions(Target::Home, x, Some(GRID)).unwrap();
    let pos = snapped.get(Target::Home).unwrap();
    assert_eq!(pos.anchor, Anchor::Left);
    assert_eq!((pos.offset / GRID).round() * GRID, pos.offset);
    let free = base.drop_positions(Target::Home, x, None).unwrap();
    let exact = free.get(Target::Home).unwrap();
    assert!((exact.offset * base.scale - (x - base.bar.x)).abs() < 0.05);
    // Right-edge items count their steps from the right edge.
    let x = base.bar.x + base.bar.width - base.notifications.width - 3.0 * base.scale;
    let pos = base
        .drop_positions(Target::Notifications, x, Some(GRID))
        .unwrap()
        .get(Target::Notifications)
        .unwrap();
    assert_eq!(pos.anchor, Anchor::Right);
    assert!(pos.offset <= 0.0 && ((pos.offset / GRID).round() * GRID - pos.offset).abs() < 0.01);
}

#[test]
fn the_pill_magnets_to_the_middle_within_two_steps_only_with_the_grid() {
    let base = layout(1280.0);
    let width = base.player.width;
    let middle = base.bar.x + base.bar.width / 2.0 - width / 2.0;
    let near = middle + (1.5 * GRID) * base.scale;
    let moved = dropped(&base, Target::Player, near, Some(GRID));
    let pos = moved.positions().get(Target::Player).unwrap();
    assert_eq!((pos.anchor, pos.offset), (Anchor::Centre, 0.0));
    assert!((moved.player.x - middle).abs() < 0.05);
    let far = middle + (3.0 * GRID) * base.scale;
    let moved = dropped(&base, Target::Player, far, Some(GRID));
    assert!(moved.positions().get(Target::Player).unwrap().offset > 0.0);
    // No grid, no magnet.
    let moved = dropped(&base, Target::Player, near, None);
    assert!(moved.positions().get(Target::Player).unwrap().offset > 0.0);
}

#[test]
fn items_keep_their_edge_when_the_window_changes_width() {
    let base = layout(1280.0);
    let positions = base
        .drop_positions(Target::Clock, base.bar.x + 300.0, Some(GRID))
        .unwrap();
    let narrow = layout(1000.0).with_positions(positions);
    let wide = layout(1920.0).with_positions(positions);
    // The distance from the edges is kept: the right-hand items stay right.
    let right =
        |l: &ToolbarLayout| l.bar.x + l.bar.width - (l.notifications.x + l.notifications.width);
    let left = |l: &ToolbarLayout| l.settings.x - l.bar.x;
    assert!((right(&narrow) - right(&wide)).abs() < 0.5);
    assert!((left(&narrow) - left(&wide)).abs() < 0.5);
    assert_clear(&narrow);
    assert_clear(&wide);
    // An item put at the right edge follows it.
    let mut right = ToolbarPositions::default();
    right.set(
        Target::Home,
        Some(ItemPos {
            anchor: Anchor::Right,
            offset: -10.0,
        }),
    );
    for width in [1000.0, 1280.0, 1920.0] {
        let layout = layout(width).with_positions(right);
        let rect = layout.home;
        let from_edge = layout.bar.x + layout.bar.width - (rect.x + rect.width);
        assert!(from_edge < layout.notifications.width + 10.0 * layout.scale + 1.0);
        assert_clear(&layout);
    }
}

#[test]
fn items_without_a_position_stay_where_the_order_puts_them() {
    let base = layout(1280.0);
    let same = base.with_positions(ToolbarPositions::default());
    assert_eq!(items(&base), items(&same));
    // Moving one item leaves the others that did not have to give way alone.
    let moved = dropped(&base, Target::Clock, base.bar.x + 500.0, None);
    assert_eq!(moved.settings, base.settings);
    assert_eq!(moved.home, base.home);
}

#[test]
fn unknown_and_absent_items_are_ignored_by_the_layout() {
    // A pin that is not on the bar (the menu shows them) has no place to move.
    let menu = ToolbarLayout::new(1280.0, H, &Theme::default(), 2);
    assert!(menu.drop_positions(Target::Pin(0), 100.0, None).is_none());
    let off = ToolbarLayout::new(
        1280.0,
        H,
        &Theme {
            toolbar_player: ToolbarPlayer::Off,
            ..theme()
        },
        1,
    );
    assert!(off.drop_positions(Target::Player, 100.0, None).is_none());
}

#[test]
fn a_let_go_item_eases_from_the_drop_to_its_place_and_hit_tests_follow() {
    let theme = theme();
    let base = layout(1280.0);
    let mut ease = ItemEase::default();
    let none = ToolbarPositions::default();
    let zero = ease.update(&none, &base, 0, &theme);
    assert_eq!(zero, [0.0; ITEM_COUNT]);
    // Let go far from home with the same positions: it comes back.
    let held = base.home.x + 300.0;
    ease.kick(Target::Home, held, base.scale);
    let start = ease.update(&none, &base, 1_000, &theme);
    let shifted = base.with_item_shift(start);
    assert!((shifted.home.x - held).abs() < 0.5, "starts at the release");
    let duration = Theme::ns(theme.player_resize_ms);
    let middle = ease.update(&none, &base, 1_000 + duration / 2, &theme);
    let shown = base.with_item_shift(middle);
    assert!(shown.home.x > base.home.x && shown.home.x < held);
    assert!(shown.target_at(shown.home.x + 1.0, shown.home.y + 1.0) == Some(Target::Home));
    let end = ease.update(&none, &base, 1_000 + duration, &theme);
    assert_eq!(end, [0.0; ITEM_COUNT]);
    assert_eq!(base.with_item_shift(end).home, base.home);
    // A change of positions eases the neighbours that moved too, and a resize does not.
    let positions = base
        .drop_positions(Target::Settings, base.home.x + 1.0, None)
        .unwrap();
    let target = base.with_positions(positions);
    let from = ease.update(&positions, &target, 10 * duration, &theme);
    assert!(from[item_index(Target::Home)] != 0.0 || from[item_index(Target::Settings)] != 0.0);
    let wide = layout(1600.0).with_positions(positions);
    let again = ease.update(&positions, &wide, 10 * duration + 1, &theme);
    assert!(again[item_index(Target::Home)].abs() <= from[item_index(Target::Home)].abs() + 1e-3);
    // Animations off: no motion at all.
    let off = Theme {
        animations: Animations::Off,
        ..theme
    };
    let mut ease = ItemEase::default();
    ease.update(&none, &base, 0, &off);
    ease.kick(Target::Home, held, base.scale);
    assert_eq!(ease.update(&none, &base, 5, &off), [0.0; ITEM_COUNT]);
}

fn white() -> AtlasRegion {
    AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: slam_render::Extent::new(1, 1),
        uv: UvRect::FULL,
    }
}

fn settings_view(registry: &Arc<FontRegistry>, theme: Theme) -> SettingsView {
    let spec = RowSpec {
        section: 0,
        kind: RowKind::Toggle { value: true },
        restart_required: false,
        group: 0,
    };
    let labels = SettingsLabels {
        sections: vec!["A".into()],
        rows: vec![RowLabels {
            label: "Row".into(),
            ..RowLabels::default()
        }],
        ..SettingsLabels::default()
    };
    SettingsView::new(Arc::clone(registry), theme, &[spec], &labels)
}

fn bar_shapes(style: ToolbarStyle, frame: &ToolbarFrame) -> usize {
    let registry = Arc::new(FontRegistry::with_builtin());
    let limits = slam_render::Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    let mut atlas = glyph_atlas(Arc::clone(&registry), &GlyphAtlasConfig::new(limits)).unwrap();
    let theme = Theme {
        toolbar_style: style,
        ..Theme::default()
    };
    let mut view = ToolbarView::new(Arc::clone(&registry), theme, &ToolbarLabels::default());
    let mut rows = settings_view(&registry, theme);
    let layout = ToolbarLayout::new(1280.0, H, &theme, 1);
    assert!(layout.pin_menu.is_some());
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(64),
        SpriteBatch::with_capacity(64),
    );
    view.push_bar_item(
        &mut shapes,
        &mut text,
        &mut atlas,
        &mut rows,
        frame,
        &layout,
        Target::PinMenu,
        layout.pin_menu.unwrap(),
        None,
        0,
        white(),
    );
    shapes.len()
}

#[test]
fn the_pinned_menu_button_has_no_plate_in_fade_and_lights_up_under_the_pointer() {
    let idle = ToolbarFrame {
        pin_count: 1,
        ..ToolbarFrame::default()
    };
    let hovered = ToolbarFrame {
        hover: Some(Target::PinMenu),
        ..idle
    };
    assert_eq!(bar_shapes(ToolbarStyle::Fade, &idle), 0);
    assert_eq!(bar_shapes(ToolbarStyle::Fade, &hovered), 0);
    assert!(bar_shapes(ToolbarStyle::Solid, &idle) > 0);
}

#[test]
fn the_grid_ticks_are_capped_and_span_the_bar() {
    let base = layout(3840.0);
    let (first, pitch, count) = base.grid_ticks(4.0, 240);
    assert_eq!(first, base.bar.x);
    assert!(count <= 240 && count > 0);
    assert!(first + pitch * (count - 1) as f32 <= base.bar.x + base.bar.width + 0.01);
}

#[test]
fn an_item_dropped_on_the_one_at_the_edge_keeps_its_place_and_that_one_hops_left() {
    // Index 1 is dropped on index 2, which sits at the right edge.
    let ws = [10.0, 10.0, 10.0];
    let mut xs = [0.0, 85.0, 90.0];
    resolve(&mut xs, &ws, Some(1), 0.0, 100.0, 2.0);
    assert_eq!(xs[1], 85.0, "the dropped one stays");
    assert_eq!(xs[2], 73.0, "the other one moves to its left");
    assert_eq!(xs[0], 0.0);
}
