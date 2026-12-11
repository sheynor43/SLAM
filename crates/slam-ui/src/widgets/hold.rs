//! Hold to confirm (ADR-0210): the reset of settings and every dangerous action. A ring or
//! a bar fills while the control is held; at full it confirms, once.
//!
//! The hold runs on the clock, not on the animation setting: with the animations off the
//! ring keeps moving, as it shows time. Only the drain after an early release follows the
//! setting.

use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::Affine;

use super::rounded;
use crate::menu::Rect;
use crate::theme::{Theme, faded};

/// What a hold understands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HoldInput {
    /// Primary button pressed at `x`, `y`: starts the hold if inside the layout's bounds.
    PointerPress { x: f32, y: f32 },
    /// Pointer moved: leaving the bounds drops a hold begun by the pointer.
    PointerMove { x: f32, y: f32 },
    /// Primary button released.
    PointerRelease,
    /// A confirming key (Enter) went down.
    KeyDown,
    /// The confirming key went up.
    KeyUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldAction {
    /// The hold filled up. Reported once per hold.
    Confirmed,
}

/// Where a held control is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoldLayout {
    pub bounds: Rect,
    pub scale: f32,
}

/// Which mark a hold's progress takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldShape {
    /// A ring lighting up round the rectangle's inscribed circle.
    Ring,
    /// A bar filling from the left.
    Bar,
}

/// The short bars a ring is drawn of, so that it reads as one arc.
pub const RING_SEGMENTS: usize = 96;

/// A hold's state on the update thread. Does not allocate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoldConfirm {
    confirm_ns: u64,
    cancel_ns: u64,
    held: bool,
    by_pointer: bool,
    confirmed: bool,
    /// The progress when the hold last started or stopped, and when.
    from: f32,
    since_ns: u64,
}

impl HoldConfirm {
    /// A hold timed by `theme`'s tokens.
    pub fn new(theme: &Theme) -> HoldConfirm {
        HoldConfirm {
            confirm_ns: Theme::ns(theme.hold_confirm_ms),
            cancel_ns: Theme::ns(theme.hold_cancel_ms),
            held: false,
            by_pointer: false,
            confirmed: false,
            from: 0.0,
            since_ns: 0,
        }
    }

    /// Takes the times of `theme` (the animation setting changed).
    pub fn retime(&mut self, theme: &Theme) {
        self.confirm_ns = Theme::ns(theme.hold_confirm_ms);
        self.cancel_ns = Theme::ns(theme.hold_cancel_ms);
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    /// The fill, `0.0..=1.0`, at `now_ns`.
    pub fn progress(&self, now_ns: u64) -> f32 {
        if self.held {
            let elapsed = now_ns.saturating_sub(self.since_ns) as f64;
            (self.from + (elapsed / self.confirm_ns as f64) as f32).min(1.0)
        } else {
            let t = crate::anim::progress(self.since_ns, now_ns, self.cancel_ns);
            self.from * (1.0 - t)
        }
    }

    /// Advances the clock: reports [`HoldAction::Confirmed`] the first time a hold is full.
    pub fn update(&mut self, now_ns: u64) -> Option<HoldAction> {
        if self.held && !self.confirmed && self.progress(now_ns) >= 1.0 {
            self.confirmed = true;
            return Some(HoldAction::Confirmed);
        }
        None
    }

    fn begin(&mut self, now_ns: u64, by_pointer: bool) {
        if self.held {
            return;
        }
        self.from = self.progress(now_ns);
        self.since_ns = now_ns;
        self.held = true;
        self.by_pointer = by_pointer;
        self.confirmed = false;
    }

    /// Drops a hold in progress (the control was disabled or lost the pointer); the fill
    /// drains as after an early release.
    pub fn cancel(&mut self, now_ns: u64) {
        self.end(now_ns);
    }

    fn end(&mut self, now_ns: u64) {
        if !self.held {
            return;
        }
        self.from = self.progress(now_ns);
        self.since_ns = now_ns;
        self.held = false;
        self.confirmed = false;
    }

    /// Applies `input` at `now_ns`; time passed since the last call counts first, so a
    /// release that comes after the hold filled up still confirms.
    pub fn input(
        &mut self,
        input: HoldInput,
        layout: &HoldLayout,
        now_ns: u64,
    ) -> Option<HoldAction> {
        let action = self.update(now_ns);
        match input {
            HoldInput::PointerPress { x, y } => {
                if layout.bounds.contains(x, y) {
                    self.begin(now_ns, true);
                }
            }
            HoldInput::PointerMove { x, y } => {
                if self.held && self.by_pointer && !layout.bounds.contains(x, y) {
                    self.end(now_ns);
                }
            }
            HoldInput::PointerRelease => {
                if self.by_pointer {
                    self.end(now_ns);
                }
            }
            HoldInput::KeyDown => self.begin(now_ns, false),
            HoldInput::KeyUp => {
                if !self.by_pointer {
                    self.end(now_ns);
                }
            }
        }
        action
    }
}

/// Draws a hold's progress: shapes only.
#[derive(Clone, Copy, Debug)]
pub struct HoldView {
    theme: Theme,
    shape: HoldShape,
}

impl HoldView {
    pub fn new(theme: Theme, shape: HoldShape) -> HoldView {
        HoldView { theme, shape }
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
    }

    /// Writes the progress into `shapes` over `rect`, in `colour` (a dim track and a lit
    /// fill). Does not allocate once the batch has room: at most [`RING_SEGMENTS`] + 2 shapes.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &self,
        shapes: &mut ShapeBatch,
        hold: &HoldConfirm,
        rect: &Rect,
        colour: slam_render::Color,
        opacity: f32,
        now_ns: u64,
        white: AtlasRegion,
        scale: f32,
    ) {
        let progress = hold.progress(now_ns);
        match self.shape {
            HoldShape::Bar => {
                if progress <= 0.0 {
                    return;
                }
                let filled = Rect {
                    width: rect.width * progress,
                    ..*rect
                };
                rounded(
                    shapes,
                    white,
                    &filled,
                    self.theme.button_radius * scale,
                    faded(colour, opacity),
                );
            }
            HoldShape::Ring => {
                // At rest the control shows no ring at all.
                if progress <= 0.0 {
                    return;
                }
                let side = rect.width.min(rect.height);
                let thick = (side * 0.12).max(2.0 * scale);
                let r = side / 2.0 - thick / 2.0;
                let centre = rect.centre();
                let step = std::f32::consts::TAU / RING_SEGMENTS as f32;
                // Each segment is a short bar lying along the tangent at the top of the
                // ring, then turned about the centre into place.
                let len = (r + thick / 2.0) * step + 0.6;
                let lit = progress * RING_SEGMENTS as f32;
                let mut segment = |angle: f32, size: [f32; 2], radius: f32, alpha: f32| {
                    let first = shapes.len();
                    shapes.push_shape(&Shape {
                        radius,
                        ..Shape::new(
                            white.texture,
                            white.uv,
                            [centre[0] - size[0] / 2.0, centre[1] - r - size[1] / 2.0],
                            size,
                            faded(colour, opacity * alpha),
                        )
                    });
                    shapes.transform_from(
                        first,
                        &Affine::about(centre, 1.0, angle, [0.0, 0.0]),
                        [1.0; 4],
                    );
                };
                for i in 0..RING_SEGMENTS {
                    let strength = (lit - i as f32).clamp(0.0, 1.0);
                    let angle = (i as f32 + 0.5) * step;
                    segment(angle, [len, thick], 0.5, 0.25 + 0.75 * strength);
                }
                // Round caps at the start and at the lit end.
                for angle in [0.0, progress * std::f32::consts::TAU] {
                    segment(angle, [thick, thick], thick / 2.0, 1.0);
                }
            }
        }
    }
}
