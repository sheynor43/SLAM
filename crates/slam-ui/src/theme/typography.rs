//! Type scale (ADR-0214). The mockups are in 1080p pixels. The menu and the default
//! HUD work in 768-high coordinates before their respective scale factors are applied.

/// Small figures that must not draw the eye (ADR-0278).
pub const LIGHT: u16 = 400;
pub const BODY: u16 = 500;
pub const STRONG: u16 = 600;
pub const CAPS: u16 = 700;
pub const MIN_FIT: f32 = 0.85;
pub const FIT_STEPS: [f32; 3] = [1.0, (1.0 + MIN_FIT) * 0.5, MIN_FIT];

pub const fn units(px: f32) -> f32 {
    px * (768.0 / 1080.0)
}

/// How much larger the toast is than its mockup: its text reads as the settings' does.
pub const NOTICE_SCALE: f32 = 1.25;

pub const XS: f32 = units(11.0);
pub const SM: f32 = units(12.5);
pub const MD: f32 = units(14.0);
pub const BASE: f32 = units(15.5);
pub const LG: f32 = units(18.0);
pub const XL: f32 = units(22.0);
pub const XXL: f32 = units(30.0);
pub const XXXL: f32 = units(40.0);
pub const GROUP_TRACKING: f32 = units(1.4);

/// Settings use the panel's own optical sizes (ADR-0215).
pub(crate) mod settings {
    use super::units;

    pub const TITLE: f32 = units(42.0);
    pub const SECTION: f32 = units(33.75);
    pub const SUBTITLE: f32 = units(19.5);
    pub const SEARCH: f32 = units(20.25);
    pub const BODY: f32 = units(18.75);
    pub const VALUE: f32 = units(18.0);
    pub const TILE_TITLE: f32 = units(22.5);
    pub const SMALL: f32 = units(16.5);
    pub const BADGE: f32 = units(12.5);
}

/// Pinned controls draw in 1080p design coordinates before the toolbar scale is applied.
pub(crate) mod pins {
    pub const MENU: f32 = 13.0;
    pub const CHIP: f32 = 14.0;
    pub const CARD_LABEL: f32 = 14.0;
    pub const CARD_TITLE: f32 = 15.0;
    pub const CONTROL: f32 = 15.0;
    /// The number in a value field: a step under the row's label.
    pub const VALUE: f32 = 12.5;
}

/// The practice bar's sizes, in the pixels of its mockup: the bar scales them itself.
pub mod practice {
    pub const TITLE: f32 = 12.0;
    pub const NOTE: f32 = 14.0;
    pub const BUTTON: f32 = 14.0;
    pub const TIME: f32 = 13.0;
    /// The metronome's panel.
    pub const PANEL_TITLE: f32 = 18.0;
    pub const PANEL_LABEL: f32 = 15.0;
    pub const PANEL_HINT: f32 = 13.5;
}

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
    fn menu_and_settings_scale_their_own_steps() {
        for height in [720.0, 1080.0, 1440.0] {
            for factor in [0.75, 1.0, 1.25, 1.5] {
                let menu = Theme::new(Default::default(), factor);
                let settings = menu.settings();
                for (theme, points) in [
                    (menu, [11.0, 12.5, 14.0, 15.5, 18.0, 22.0, 30.0, 15.5, 15.5]),
                    (
                        settings,
                        [12.5, 16.5, 18.0, 18.75, 22.5, 33.75, 42.0, 19.5, 20.25],
                    ),
                ] {
                    let scale = theme.scale(height);
                    let sizes = [
                        theme.badge_text_size,
                        theme.note_size,
                        theme.value_text_size,
                        theme.caption_size,
                        theme.widget_text_size,
                        theme.section_text_size,
                        theme.settings_title_size,
                        theme.settings_subtitle_size,
                        theme.settings_search_size,
                    ];
                    for (size, px) in sizes.into_iter().zip(points) {
                        assert!((size * scale - px * factor * height / 1080.0).abs() < 0.001);
                    }
                    assert_eq!(theme.button_text_size, theme.caption_size);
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
