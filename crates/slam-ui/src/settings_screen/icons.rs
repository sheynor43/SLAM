//! The icons of the settings sections' tabs and the toolbar (ADR-0165, ADR-0182): SLAM's own
//! set, drawn as MSDF glyphs by `slam-text`, so they are crisp at any size and take any tint.

use slam_render::Color;
use slam_render::sprite::SpriteBatch;
use slam_text::GlyphCache;
pub use slam_text::Icon;

use crate::menu::Rect;
use crate::theme::Theme;

/// Cog (the toolbar's settings button, ADR-0168).
pub(crate) const GEAR: Icon = Icon::Gear;
/// House (the toolbar's home button).
pub(crate) const HOME: Icon = Icon::Home;
/// Music note (the toolbar's player button, ADR-0178).
pub(crate) const NOTE: Icon = Icon::Note;
/// Play triangle (the player's button while paused).
pub(crate) const PLAY: Icon = Icon::Play;
/// Two bars (the player's button while playing).
pub(crate) const PAUSE: Icon = Icon::Pause;
/// Bar and a triangle pointing left.
pub(crate) const PREV: Icon = Icon::Prev;
/// Triangle pointing right and a bar.
pub(crate) const NEXT: Icon = Icon::Next;

/// Two crossing arrows (the player's shuffle).
pub(crate) const SHUFFLE: Icon = Icon::Shuffle;
/// Two arrows chasing each other (the player's repeat).
pub(crate) const REPEAT: Icon = Icon::Repeat;
/// The repeat arrows with a "1" (repeat the track).
pub(crate) const REPEAT_ONE: Icon = Icon::RepeatOne;
/// A bulleted list (the player's queue).
pub(crate) const QUEUE: Icon = Icon::Queue;

/// Number of section icons: one per section.
pub const ICONS: usize = 10;

/// The icon of section `section`; the last one's for any further section.
pub fn icon(section: usize) -> Icon {
    const ALL: [Icon; ICONS] = [
        Icon::Gear,
        Icon::Audio,
        Icon::Offset,
        Icon::Keys,
        Icon::Layout,
        Icon::Skin,
        Icon::Frame,
        Icon::Gameplay,
        Icon::Library,
        Icon::Feedback,
    ];
    ALL[section.min(ICONS - 1)]
}

/// Records `icon` centred in `rect`, `share` of its side big, in `colour` (already faded),
/// into the text batch. Does not allocate once the batch has room.
pub fn push_icon(
    text: &mut SpriteBatch,
    glyphs: &mut GlyphCache,
    rect: &Rect,
    share: f32,
    colour: Color,
    icon: Icon,
    theme: &Theme,
) {
    let side = rect.width.min(rect.height) * share;
    let x0 = rect.x + (rect.width - side) / 2.0;
    let y0 = rect.y + (rect.height - side) / 2.0;
    crate::text::push_icon(text, glyphs, icon, [x0, y0], side, colour, theme);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_has_its_own_icon_and_general_is_the_gear() {
        assert_eq!(icon(0), Icon::Gear);
        assert_eq!(icon(1), Icon::Audio);
        assert_eq!(icon(ICONS - 1), Icon::Feedback);
        for a in 0..ICONS {
            for b in a + 1..ICONS {
                assert_ne!(icon(a), icon(b), "sections {a} and {b} share an icon");
            }
        }
        const { assert!(ICONS <= crate::settings_screen::MAX_SECTIONS) };
    }
}
