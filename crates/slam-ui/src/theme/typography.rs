//! Type scale (ADR-0214). The mockups are in 1080p pixels. The menu and the default
//! HUD work in 768-high coordinates before their respective scale factors are applied.

pub const BODY: u16 = 500;
pub const STRONG: u16 = 600;
pub const CAPS: u16 = 700;
pub const MIN_FIT: f32 = 0.85;
pub const FIT_STEPS: [f32; 3] = [1.0, (1.0 + MIN_FIT) * 0.5, MIN_FIT];

const fn units(px: f32) -> f32 {
    px * (768.0 / 1080.0)
}

pub const XS: f32 = units(11.0);
pub const SM: f32 = units(12.5);
pub const MD: f32 = units(14.0);
pub const BASE: f32 = units(15.5);
pub const LG: f32 = units(18.0);
pub const XL: f32 = units(22.0);
pub const XXL: f32 = units(30.0);
pub const XXXL: f32 = units(40.0);
pub const GROUP_TRACKING: f32 = units(1.4);

/// Display figures have their own sizes, independent of the menu's heading steps.
pub mod display {
    use super::units;

    /// The stable skin header uses 640 × 480 coordinates before its own layout scale.
    pub const STABLE_HEADER: f32 = 36.0 * (480.0 / 1080.0);
    pub const RANK: f32 = units(225.0);
    pub const SCORE: f32 = units(56.25);
    pub const COMBO: f32 = SCORE;
    pub const ACCURACY: f32 = units(33.75);
    pub const COUNTDOWN: f32 = units(46.0);
    pub const VOLUME: f32 = units(40.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn menu_and_settings_use_the_same_physical_steps() {
        for height in [720.0, 1080.0, 1440.0] {
            for factor in [0.75, 1.0, 1.25, 1.5] {
                let menu = Theme::new(Default::default(), factor);
                for theme in [menu, menu.settings()] {
                    let scale = theme.scale(height);
                    let check = |size: f32, px: f32| {
                        assert!((size * scale - px * factor * height / 1080.0).abs() < 0.001);
                    };
                    check(theme.badge_text_size, 11.0);
                    check(theme.note_size, 12.5);
                    check(theme.value_text_size, 14.0);
                    check(theme.caption_size, 15.5);
                    check(theme.button_text_size, 15.5);
                    check(theme.widget_text_size, 18.0);
                    check(theme.section_text_size, 22.0);
                    check(theme.settings_title_size, 30.0);
                    assert_eq!(theme.note_face(scale).weight, BODY);
                    assert_eq!(theme.caption_face(scale).weight, BODY);
                    assert_eq!(theme.heading_weight, STRONG);
                }
                assert!(
                    (menu.results_title_size * menu.scale(height)
                        - 40.0 * factor * height / 1080.0)
                        .abs()
                        < 0.001
                );
            }
        }
        assert_eq!([BODY, STRONG, CAPS], [500, 600, 700]);
        assert_eq!(MIN_FIT, 0.85);
    }
}
