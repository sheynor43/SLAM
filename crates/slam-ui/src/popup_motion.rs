//! The one motion of every toolbar popup (ADR-0233): the player's card and window, the
//! queue and playlists panel, the pinned setting's window and the toolbar's dropdowns.
//!
//! Opening takes `toolbar_popup_open_ms`: size from `toolbar_popup_scale_from` to 1 about the
//! anchor on the bar and `toolbar_popup_slide` of travel away from the bar, slow at first,
//! fast in the middle and slow again (ADR-0283), while the opacity comes ahead of them, so
//! that the slow start is seen. Closing runs it back in `toolbar_popup_close_ms`.
//! `animations = reduced` fades only, `off` is at once.
//!
//! A popup keeps a linear level that moves with the clock (see [`step`]); [`shown`] turns
//! it into the eased 0 to 1 the drawing uses, and [`Pose`] into the transform. Pure and
//! allocation-free.

use slam_render::shape::ShapeBatch;
use slam_render::sprite::{Affine, SpriteBatch};

use crate::anim::{ease_in_out_cubic, ease_out_cubic};
use crate::theme::{Animations, Theme};

/// Frames further apart than this move the level as if they were this far apart.
const MAX_STEP_NS: u64 = 100_000_000;

/// The time a popup takes to open (`opening`) or to close, in milliseconds; 0 when the
/// animations are off.
pub fn duration_ms(theme: &Theme, opening: bool) -> f32 {
    if theme.animations == Animations::Off {
        0.0
    } else if opening {
        theme.toolbar_popup_open_ms
    } else {
        theme.toolbar_popup_close_ms
    }
}

/// `level` (0 closed, 1 open, linear in time) moved `dt_ns` towards open (`opening`) or
/// closed.
pub fn step(level: f32, opening: bool, dt_ns: u64, theme: &Theme) -> f32 {
    let ms = duration_ms(theme, opening);
    let target = f32::from(opening);
    if ms <= 0.0 {
        return target;
    }
    let delta = (dt_ns.min(MAX_STEP_NS) as f64 / (f64::from(ms) * 1e6)) as f32;
    if opening {
        (level + delta).min(1.0)
    } else {
        (level - delta).max(0.0)
    }
}

/// The eased 0 to 1 for a linear `level`, the same both ways, so that a popup turned back
/// halfway goes on from where it is.
pub fn shown(level: f32) -> f32 {
    ease_in_out_cubic(level)
}

/// The linear level that [`shown`] eased to `t`.
fn level_of(t: f32) -> f32 {
    if t < 0.5 {
        (t / 4.0).cbrt()
    } else {
        1.0 - ((1.0 - t) / 4.0).cbrt()
    }
}

/// The popup's pose at `shown` (0 to 1): its opacity and, with full animations, its size
/// and its offset away from the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub alpha: f32,
    pub size: f32,
    /// Added to the popup's y, in pixels: negative while it is still on its way.
    pub dy: f32,
}

impl Pose {
    pub fn at(theme: &Theme, shown: f32, ui_scale: f32) -> Pose {
        let t = shown.clamp(0.0, 1.0);
        if theme.animations == Animations::Full {
            Pose {
                alpha: ease_out_cubic(level_of(t)),
                size: theme.toolbar_popup_scale_from + (1.0 - theme.toolbar_popup_scale_from) * t,
                dy: (t - 1.0) * theme.toolbar_popup_slide * ui_scale,
            }
        } else {
            Pose {
                alpha: t,
                size: 1.0,
                dy: 0.0,
            }
        }
    }

    /// Only the size: for what draws its own opacity and offset (the pinned setting's window
    /// fades and slides its parts itself).
    pub fn size_only(self) -> Pose {
        Pose {
            alpha: 1.0,
            dy: 0.0,
            ..self
        }
    }

    pub fn is_settled(&self) -> bool {
        self.alpha >= 1.0 && self.size == 1.0 && self.dy == 0.0
    }

    /// Moves, scales and fades what was drawn since `first` (shapes, sprites) about
    /// `pivot`, the anchor on the bar's edge.
    pub fn apply(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        first: (usize, usize),
        pivot: [f32; 2],
    ) {
        if self.is_settled() {
            return;
        }
        let map = Affine::about(pivot, self.size, 0.0, [0.0, self.dy]);
        let tint = [1.0, 1.0, 1.0, self.alpha];
        shapes.transform_from(first.0, &map, tint);
        text.transform_from(first.1, &map, tint);
    }
}

/// A popup's level, stepped by the frames that draw it. For popups that are not drawn by
/// something that already keeps one (the pinned setting's window, a dropdown).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PopupMotion {
    level: f32,
    last_ns: Option<u64>,
}

impl PopupMotion {
    /// Steps to `now_ns` towards open or closed and returns the eased level.
    pub fn update(&mut self, open: bool, now_ns: u64, theme: &Theme) -> f32 {
        let dt = self.last_ns.map_or(0, |last| now_ns.saturating_sub(last));
        self.last_ns = Some(now_ns);
        self.level = step(self.level, open, dt, theme);
        shown(self.level)
    }

    /// Starts from closed again, as when another popup takes the place.
    pub fn restart(&mut self) {
        *self = PopupMotion::default();
    }

    pub fn level(&self) -> f32 {
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn run(open: bool, ms: u64, theme: &Theme) -> f32 {
        let mut level = f32::from(!open);
        for _ in 0..ms / 4 {
            level = step(level, open, 4 * MS, theme);
        }
        level
    }

    #[test]
    fn opens_in_280_ms_and_closes_in_180() {
        let theme = Theme::default();
        assert!(run(true, 272, &theme) < 1.0);
        assert_eq!(run(true, 284, &theme), 1.0);
        assert!(run(false, 172, &theme) > 0.0);
        assert_eq!(run(false, 184, &theme), 0.0);
    }

    #[test]
    fn it_starts_and_ends_slowly_and_is_seen_early() {
        assert_eq!((shown(0.0), shown(1.0)), (0.0, 1.0));
        assert!(shown(0.2) < 0.05 && shown(0.8) > 0.95);
        assert!(shown(0.6) - shown(0.4) > 0.4, "fast in the middle");
        for level in [0.0, 0.1, 0.5, 0.7, 1.0] {
            assert!((level_of(shown(level)) - level).abs() < 1e-3, "{level}");
        }
        let early = Pose::at(&Theme::default(), shown(0.2), 1.0);
        assert!(early.alpha > 0.45, "{early:?}");
    }

    #[test]
    fn off_is_at_once_and_reduced_only_fades() {
        let off = Theme {
            animations: Animations::Off,
            ..Theme::default()
        };
        assert_eq!(step(0.0, true, 0, &off), 1.0);
        assert_eq!(step(1.0, false, 0, &off), 0.0);
        let reduced = Theme {
            animations: Animations::Reduced,
            ..Theme::default()
        };
        let pose = Pose::at(&reduced, 0.5, 1.0);
        assert_eq!((pose.alpha, pose.size, pose.dy), (0.5, 1.0, 0.0));
        let full = Pose::at(&Theme::default(), 0.0, 2.0);
        assert_eq!(full.size, Theme::default().toolbar_popup_scale_from);
        assert_eq!(full.dy, -Theme::default().toolbar_popup_slide * 2.0);
        assert!(Pose::at(&Theme::default(), 1.0, 1.0).is_settled());
    }

    #[test]
    fn a_stepping_popup_closes_from_where_it_is() {
        let theme = Theme::default();
        let mut motion = PopupMotion::default();
        motion.update(true, 0, &theme);
        let open = motion.update(true, 100 * MS, &theme);
        assert!(open > 0.0 && open < 1.0);
        let before = motion.level();
        motion.update(false, 140 * MS, &theme);
        assert!(motion.level() < before && motion.level() > 0.0);
    }
}
