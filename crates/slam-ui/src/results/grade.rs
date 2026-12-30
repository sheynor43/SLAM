//! The colours of a results element of the player's own (ADR-0313): brightness, contrast,
//! saturation, hue and a tint, kept among the element's settings under `slam_` names. lazer
//! reads only the settings its components have, so a skin carrying these stays its own to
//! lazer; it drops them only if lazer saves the skin again.

use serde_json::Value;
use slam_render::grade::Grade;

use crate::hud_layout::LayoutElement;

pub const BRIGHTNESS: &str = "slam_brightness";
pub const CONTRAST: &str = "slam_contrast";
pub const SATURATION: &str = "slam_saturation";
pub const HUE: &str = "slam_hue";
pub const TINT: &str = "slam_tint";
/// lazer's tint of a `SkinnableSprite`, which an image of the results screen takes too.
const IMAGE_TINT: &str = "tint_colour";

/// `#RRGGBB` (or `RRGGBB`) as sRGB channels.
fn hex(text: &str) -> Option<[f32; 3]> {
    let text = text.strip_prefix('#').unwrap_or(text);
    if text.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(text, 16).ok()?;
    Some([16, 8, 0].map(|shift| ((v >> shift) & 0xff) as f32 / 255.0))
}

/// The grade `e`'s settings ask for; [`Grade::NONE`] where they ask nothing or what they
/// hold cannot be read.
pub fn grade_of(e: &LayoutElement) -> Grade {
    let number = |key: &str, lo: f32, hi: f32, default: f32| {
        e.properties
            .get(key)
            .and_then(Value::as_f64)
            .map_or(default, |v| (v as f32).clamp(lo, hi))
    };
    Grade {
        brightness: number(BRIGHTNESS, -1.0, 1.0, 0.0),
        contrast: number(CONTRAST, 0.0, 2.0, 1.0),
        saturation: number(SATURATION, 0.0, 2.0, 1.0),
        hue: number(HUE, -180.0, 180.0, 0.0),
        // An image's tint is lazer's own setting of its sprite.
        tint: [TINT, IMAGE_TINT]
            .into_iter()
            .filter(|key| *key == TINT || crate::hud_editor::is_image(e))
            .find_map(|key| e.properties.get(key).and_then(Value::as_str).and_then(hex))
            .unwrap_or([1.0; 3]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud_layout::{Anchor, ComponentKind};

    #[test]
    fn an_element_s_own_colours_are_read_and_bounded() {
        let mut e = LayoutElement::new(ComponentKind::ResultsTiles, Anchor::TopLeft, [0.0; 2]);
        assert!(grade_of(&e).is_none());
        e.properties.insert(BRIGHTNESS.into(), 3.0.into());
        e.properties.insert(HUE.into(), 90.0.into());
        e.properties.insert(TINT.into(), "#FF8000".into());
        e.properties.insert(SATURATION.into(), "much".into());
        let g = grade_of(&e);
        assert_eq!(g.brightness, 1.0);
        assert_eq!(g.hue, 90.0);
        assert_eq!(g.saturation, 1.0);
        assert!((g.tint[1] - 128.0 / 255.0).abs() < 1e-6 && g.tint[2] == 0.0);
    }
}
