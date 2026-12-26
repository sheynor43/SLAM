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
