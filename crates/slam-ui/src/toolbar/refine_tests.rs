//! The Fade style's plateless icon buttons and the player's windows on its surface
//! (ADR-0233).

use std::sync::Arc;

use slam_render::atlas::{AtlasRegion, UvRect};
use slam_render::hal::Origin;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_render::textures::TextureId;
use slam_text::{FontRegistry, GlyphAtlasConfig, GlyphCache, glyph_atlas};

use super::*;
use crate::settings_screen::{RowKind, RowLabels, RowSpec, SettingsLabels, SettingsView};

const W: f32 = 1280.0;
const H: f32 = 720.0;

fn white() -> AtlasRegion {
    AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: slam_render::Extent::new(1, 1),
        uv: UvRect::FULL,
    }
}

fn glyphs(registry: &Arc<FontRegistry>) -> GlyphCache {
    let limits = slam_render::Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    };
    glyph_atlas(Arc::clone(registry), &GlyphAtlasConfig::new(limits)).unwrap()
}

fn rows(registry: &Arc<FontRegistry>, theme: Theme) -> SettingsView {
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

fn theme(style: ToolbarStyle, player: ToolbarPlayer) -> Theme {
    Theme {
        toolbar_style: style,
        pinned_style: PinnedStyle::Icons,
        toolbar_player: player,
        ..Theme::default()
    }
}

/// Whether the quad `i` of `shapes` shades from its top to its bottom.
fn is_gradient(shapes: &ShapeBatch, i: usize) -> bool {
    let v = shapes.vertices();
    v[i * 4].colour != v[i * 4 + 2].colour
}

fn width_of(shapes: &ShapeBatch, i: usize) -> f32 {
    let v = shapes.vertices();
    v[i * 4 + 1].position[0] - v[i * 4].position[0]
}

#[test]
fn fade_icon_buttons_are_just_the_icon_at_rest_and_under_the_pointer() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut atlas = glyphs(&registry);
    for (style, plates) in [
        (ToolbarStyle::Fade, false),
        (ToolbarStyle::Glass, true),
        (ToolbarStyle::Solid, true),
    ] {
        let theme = theme(style, ToolbarPlayer::Button);
        let mut view = ToolbarView::new(Arc::clone(&registry), theme, &ToolbarLabels::default());
        let mut settings = rows(&registry, theme);
        let layout = ToolbarLayout::new(W, H, &theme, 1);
        for hovered in [false, true] {
            for item in [Target::Settings, Target::Home, Target::Notifications] {
                let frame = ToolbarFrame {
                    hover: hovered.then_some(item),
                    pins: [0; MAX_PINS],
                    pin_count: 1,
                    ..ToolbarFrame::default()
                };
                let (mut shapes, mut text) = (
                    ShapeBatch::with_capacity(64),
                    SpriteBatch::with_capacity(64),
                );
                view.push_bar_item(
                    &mut shapes,
                    &mut text,
                    &mut atlas,
                    &mut settings,
                    &frame,
                    &layout,
                    item,
                    layout.item(item).unwrap(),
                    None,
                    0,
                    white(),
                );
                if plates {
                    // Under the pointer these have a plate, in Glass also at rest.
                    assert!(
                        !shapes.is_empty() || (!hovered && style == ToolbarStyle::Solid),
                        "{style:?} {item:?} hovered {hovered}"
                    );
                } else {
                    assert!(shapes.is_empty(), "{style:?} {item:?} hovered {hovered}");
                }
            }
        }
    }
    // The pinned icon too.
    let theme = theme(ToolbarStyle::Fade, ToolbarPlayer::Button);
    let mut view = ToolbarView::new(Arc::clone(&registry), theme, &ToolbarLabels::default());
    let mut settings = rows(&registry, theme);
    let layout = ToolbarLayout::new(W, H, &theme, 1);
    let frame = ToolbarFrame {
        hover: Some(Target::Pin(0)),
        pin_count: 1,
        ..ToolbarFrame::default()
    };
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(64),
        SpriteBatch::with_capacity(64),
    );
    view.push_bar_item(
        &mut shapes,
        &mut text,
        &mut atlas,
        &mut settings,
        &frame,
        &layout,
        Target::Pin(0),
        layout.pins()[0],
        None,
        0,
        white(),
    );
    assert!(shapes.is_empty(), "a pinned icon has no plate in Fade");
}

#[test]
fn the_icon_brightens_under_the_pointer_in_fade_only() {
    let fade = theme(ToolbarStyle::Fade, ToolbarPlayer::Button);
    let rest = icon_ink(&fade, false);
    let lit = icon_ink(&fade, true);
    assert!(rest.a < lit.a && lit == fade.text);
    for style in [
        ToolbarStyle::Solid,
        ToolbarStyle::Glass,
        ToolbarStyle::Floating,
    ] {
        let theme = theme(style, ToolbarPlayer::Button);
        assert_eq!(icon_ink(&theme, false), theme.text);
        assert_eq!(icon_ink(&theme, true), theme.text);
    }
}

#[test]
fn the_pill_is_plain_in_fade_and_its_plate_comes_with_the_pointer() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut atlas = glyphs(&registry);
    let theme = theme(ToolbarStyle::Fade, ToolbarPlayer::Pill);
    let mut view = ToolbarView::new(Arc::clone(&registry), theme, &ToolbarLabels::default());
    view.lay_out_for(W, H);
    let layout = ToolbarLayout::new(W, H, &theme, 1).with_player_text([110.0, 60.0]);
    let (mut shapes, mut text) = (
        ShapeBatch::with_capacity(64),
        SpriteBatch::with_capacity(64),
    );
    let plate = layout.pill_parts().plate;
    let mut draw = |view: &mut ToolbarView, hover: bool, now: u64| {
        shapes.clear();
        text.clear();
        let frame = ToolbarFrame {
            hover: hover.then_some(Target::Player),
            ..ToolbarFrame::default()
        };
        view.player.push_item(
            &mut view.type_setter,
            &mut shapes,
            &mut text,
            &mut atlas,
            &layout,
            layout.player,
            &frame,
            &NowPlayingText::default(),
            &PlayerArt::default(),
            now,
            white(),
        );
        (0..shapes.len())
            .find(|&i| (width_of(&shapes, i) - plate.width).abs() < 4.0)
            .map(|i| (is_gradient(&shapes, i), shapes.vertices()[i * 4].colour[3]))
    };
    assert_eq!(draw(&mut view, false, 0), None, "no plate at rest");
    let ms = 1_000_000;
    let early = draw(&mut view, true, 10 * ms).expect("the plate starts to come");
    assert!(!early.0, "flat, not a textured gradient");
    let settled = draw(&mut view, true, 2_000 * ms).expect("the plate is there");
    assert!(settled.1 > early.1, "{settled:?} {early:?}");
    for t in 0..40 {
        draw(&mut view, false, (2_000 + 100 * t) * ms);
    }
    let gone = draw(&mut view, false, 6_100 * ms);
    assert_eq!(gone, None, "and goes again");
}

#[test]
fn the_players_windows_are_on_the_fade_surface_in_fade() {
    let registry = Arc::new(FontRegistry::with_builtin());
    let mut atlas = glyphs(&registry);
    for player in [ToolbarPlayer::Pill, ToolbarPlayer::Button] {
        let mut found = [false; 2];
        for (k, style) in [ToolbarStyle::Solid, ToolbarStyle::Fade]
            .into_iter()
            .enumerate()
        {
            let theme = theme(style, player);
            let mut view =
                ToolbarView::new(Arc::clone(&registry), theme, &ToolbarLabels::default());
            view.lay_out_for(W, H);
            let layout = ToolbarLayout::new(W, H, &theme, 1).with_player_text([110.0, 60.0]);
            let popup = PlayerFrame {
                since_ns: 0,
                hover: None,
                pressed: None,
                bar_hover: false,
                seeking: false,
                queue_open: true,
                panel: PanelFrame::default(),
            };
            let (mut shapes, mut text) = (
                ShapeBatch::with_capacity(512),
                SpriteBatch::with_capacity(512),
            );
            // A long while after the popup opened: fully there.
            for now in [0, 400_000_000, 800_000_000] {
                shapes.clear();
                text.clear();
                view.player.push(
                    &mut view.type_setter,
                    &mut shapes,
                    &mut text,
                    &mut atlas,
                    &layout,
                    Some(&popup),
                    &NowPlayingFrame::default(),
                    &NowPlayingText::default(),
                    &PlayerArt::default(),
                    now,
                    white(),
                );
            }
            let window = layout.player_rects(0.0).popup;
            found[k] = (0..shapes.len()).any(|i| {
                (width_of(&shapes, i) - window.width).abs() < 4.0 && is_gradient(&shapes, i)
            });
        }
        assert_eq!(found, [false, true], "{player:?}: gradient only in Fade");
    }
}
