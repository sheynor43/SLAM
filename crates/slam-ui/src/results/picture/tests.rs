use super::*;
use crate::results::board::Card;
use crate::results::parts::{builtin_section, new_element};
use slam_render::atlas::UvRect;
use slam_render::textures::TextureId;
use slam_render::{Extent, Limits, Origin};
use slam_text::{GlyphAtlasConfig, glyph_atlas};

fn white() -> AtlasRegion {
    AtlasRegion {
        texture: TextureId(0),
        origin: Origin::new(0, 0),
        size: Extent::new(1, 1),
        uv: UvRect::FULL,
    }
}

#[test]
fn the_boxes_stay_in_their_rectangle() {
    let theme = Theme::default();
    let picture = BoardPicture::new(
        Arc::new(FontRegistry::with_builtin()),
        theme,
        BoardLabels::default(),
    );
    let mut section = builtin_section(1920.0, 1080.0, &theme);
    // A card dragged half out of the screen is cut at its edge.
    let mut card = new_element(Part::Card(Card::Local));
    card.position = [320.0, 0.0];
    section.push(card);
    let rect = Rect {
        x: 100.0,
        y: 50.0,
        width: 192.0,
        height: 108.0,
    };
    let mut shapes = ShapeBatch::with_capacity(64);
    let mut text = SpriteBatch::with_capacity(8);
    let registry = Arc::new(FontRegistry::with_builtin());
    let config = GlyphAtlasConfig::new(Limits {
        max_texture_size: 4096,
        max_uniform_block_size: 16384,
        max_uniform_buffer_slots: 12,
        max_texture_slots: 16,
    });
    let mut glyphs = glyph_atlas(registry, &config).unwrap();
    picture.push_boxes(
        &mut shapes,
        &mut text,
        &mut glyphs,
        white(),
        &rect,
        &section,
        1.0,
    );
    assert!(shapes.len() >= Part::ALL.len());
    for v in shapes.vertices() {
        let [x, y] = v.position;
        assert!(
            (99.9..=292.1).contains(&x) && (49.9..=158.1).contains(&y),
            "{x} {y}"
        );
    }
}

#[test]
fn the_built_in_slam_is_laid_out_for_the_window_at_any_interface_scale() {
    // At a smaller interface scale and in a wider window, the built-in layout fills the
    // picture as the results screen does, not a corner of it (ADR-0313).
    let theme = Theme {
        ui_scale: 0.8,
        ..Theme::default()
    };
    let picture = BoardPicture::new(
        Arc::new(FontRegistry::with_builtin()),
        theme,
        BoardLabels::default(),
    );
    let section = builtin_section(1920.0, 1080.0, &Theme::default());
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1235.0,
        height: 660.0,
    };
    let laid = picture.layout(&section, &rect);
    let screen = BoardLayout::new(rect.width, rect.height, &theme);
    let boxes = |layout: &BoardLayout| -> Vec<[f32; 2]> {
        layout
            .parts()
            .iter()
            .map(|p| p.map.apply([p.size[0], p.size[1]]))
            .collect()
    };
    assert_eq!(boxes(&laid), boxes(&screen));
    // Its rightmost card ends near the picture's right edge.
    let right = boxes(&laid).iter().map(|p| p[0]).fold(0.0_f32, f32::max);
    assert!(right > rect.width * 0.9, "{right}");
    // A layout of the player's own keeps its places.
    let mut own = section.clone();
    own[0].position[0] += 10.0;
    let own_laid = picture.layout(&own, &rect);
    assert_ne!(boxes(&own_laid), boxes(&screen));
}

#[test]
fn the_editor_s_canvas_draws_the_parts_where_its_boxes_are() {
    // The boxes come from the section's coordinates; a section equal to the built-in one is
    // no exception, at any interface scale and window shape.
    let theme = Theme {
        ui_scale: 0.8,
        ..Theme::default()
    };
    let picture = BoardPicture::new(
        Arc::new(FontRegistry::with_builtin()),
        theme,
        BoardLabels::default(),
    );
    let section = builtin_section(1920.0, 1080.0, &Theme::default());
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1400.0,
        height: 1050.0,
    };
    let boxes = BoardLayout::from_section(&section, rect.width, rect.height, &theme);
    let drawn = picture.edited_layout(&section, &rect);
    let corners = |layout: &BoardLayout| -> Vec<[[f32; 2]; 2]> {
        let corners = layout.parts().iter();
        corners
            .map(|p| [p.map.apply([0.0, 0.0]), p.map.apply(p.size)])
            .collect()
    };
    assert_eq!(corners(&drawn), corners(&boxes));
}

#[test]
fn every_results_component_has_a_picture_and_the_huds_have_none() {
    // The editor's cards of the results screen's components show them as the screen draws
    // them (ADR-0313).
    for (i, c) in crate::hud_editor::CATALOGUE.iter().enumerate() {
        match (c.group.results_only(), thumbnail(i)) {
            (true, Some(_)) | (false, None) => {}
            (results, shown) => panic!("{}: {results} {shown:?}", c.name_key),
        }
    }
}
