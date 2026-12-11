//! A boolean switch.

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;

use super::focus::push_focus_ring_rounded;
use super::{Look, draw};
use crate::anim::{Towards, ease_out_cubic};
use crate::menu::Rect;
use crate::theme::{Theme, faded};

/// What a toggle understands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToggleInput {
    /// Keyboard activation (Enter, Space).
    Activate,
    /// Primary button pressed at `x`, `y` in layout units.
    PointerPress { x: f32, y: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleAction {
    /// The value changed to this.
    Changed(bool),
}

/// Where a toggle is: its whole `bounds` are clickable, the switch is at the right edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToggleLayout {
    pub bounds: Rect,
    pub track: Rect,
    pub scale: f32,
}

impl ToggleLayout {
    /// `scale` is pixels per reference unit (see [`Theme::scale`]).
    pub fn new(bounds: Rect, theme: &Theme, scale: f32) -> ToggleLayout {
        let (width, height) = (
            theme.widget_toggle_width * scale,
            theme.widget_toggle_height * scale,
        );
        ToggleLayout {
            bounds,
            track: Rect {
                x: bounds.x + bounds.width - width,
                y: bounds.y + (bounds.height - height) / 2.0,
                width,
                height,
            },
            scale,
        }
    }
}

/// A toggle's state on the update thread.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Toggle {
    value: bool,
    focused: bool,
    /// The knob's place, 0 (off) to 1 (on), when the value changed through
    /// [`Toggle::input_at`].
    knob: Towards,
}

impl Toggle {
    pub fn new(value: bool) -> Toggle {
        Toggle {
            value,
            focused: false,
            knob: Towards::rest(if value { 1.0 } else { 0.0 }, 0),
        }
    }

    /// Whether the toggle has keyboard focus (draws the focus ring).
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Where the knob is at `now_ns`, 0 (off) to 1 (on). A value changed without
    /// [`Toggle::input_at`] shows as already there.
    pub fn knob_at(&self, now_ns: u64, slide_ns: u64) -> f32 {
        let actual = if self.value { 1.0 } else { 0.0 };
        self.knob.shown(actual, now_ns, slide_ns, ease_out_cubic)
    }

    /// Sets the value (no action) and slides the knob to it over `slide_ns`: a reset to the
    /// default.
    pub fn set_at(&mut self, value: bool, now_ns: u64, slide_ns: u64) {
        let from = self.knob_at(now_ns, slide_ns);
        self.value = value;
        self.knob = Towards::rest(from, now_ns);
        let to = if value { 1.0 } else { 0.0 };
        self.knob.aim(to, now_ns, slide_ns, ease_out_cubic);
    }

    /// [`Toggle::input`] that slides the knob over `slide_ns` (see [`Theme::control_slide_ms`]).
    pub fn input_at(
        &mut self,
        input: ToggleInput,
        layout: &ToggleLayout,
        now_ns: u64,
        slide_ns: u64,
    ) -> Option<ToggleAction> {
        let from = self.knob_at(now_ns, slide_ns);
        let action = self.input(input, layout)?;
        self.knob = Towards::rest(from, now_ns);
        let to = if self.value { 1.0 } else { 0.0 };
        self.knob.aim(to, now_ns, slide_ns, ease_out_cubic);
        Some(action)
    }

    pub fn value(&self) -> bool {
        self.value
    }

    /// Sets the value without reporting an action.
    pub fn set(&mut self, value: bool) {
        self.value = value;
    }

    /// Applies `input`. Does not allocate.
    pub fn input(&mut self, input: ToggleInput, layout: &ToggleLayout) -> Option<ToggleAction> {
        let hit = match input {
            ToggleInput::Activate => true,
            ToggleInput::PointerPress { x, y } => layout.bounds.contains(x, y),
        };
        if !hit {
            return None;
        }
        self.value = !self.value;
        Some(ToggleAction::Changed(self.value))
    }
}

/// The draw side of [`Toggle`]: shapes only.
#[derive(Clone, Copy, Debug)]
pub struct ToggleView {
    theme: Theme,
}

impl ToggleView {
    pub fn new(theme: Theme) -> ToggleView {
        ToggleView { theme }
    }

    /// Writes the switch into `shapes`, the knob settled. Does not allocate once the batch
    /// has room.
    pub fn push(
        &self,
        shapes: &mut ShapeBatch,
        toggle: &Toggle,
        layout: &ToggleLayout,
        opacity: f32,
        white: AtlasRegion,
    ) {
        self.push_at(shapes, toggle, layout, opacity, white, u64::MAX);
    }

    /// [`ToggleView::push`] at `now_ns`: the knob slides after [`Toggle::input_at`].
    pub fn push_at(
        &self,
        shapes: &mut ShapeBatch,
        toggle: &Toggle,
        layout: &ToggleLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let theme = &self.theme;
        let s = layout.scale;
        let at = toggle.knob_at(now_ns, Theme::ns(theme.toggle_ms));
        // Solid: the track fades from the off step to the scheme's colour with the knob.
        let track_fill = super::button::mix(theme.bg[3], theme.primary, at);
        draw(
            shapes,
            white,
            &layout.track,
            faded(track_fill, opacity),
            Look::Pill,
            theme,
            s,
        );
        let pad = theme.widget_knob_pad * layout.scale;
        let size = layout.track.height - 2.0 * pad;
        let travel = layout.track.width - 2.0 * pad - size;
        // The knob stretches on its way (most half-way) and is whole again at the ends.
        let width = size * (1.0 + theme.toggle_stretch * 4.0 * at * (1.0 - at));
        let centre = layout.track.x + pad + size / 2.0 + travel * at;
        let knob = Rect {
            x: (centre - width / 2.0).clamp(
                layout.track.x + pad,
                layout.track.x + layout.track.width - pad - width,
            ),
            y: layout.track.y + pad,
            width,
            height: size,
        };
        draw(
            shapes,
            white,
            &knob,
            faded(theme.text, opacity),
            Look::Pill,
            theme,
            s,
        );
        if toggle.focused {
            push_focus_ring_rounded(
                shapes,
                white,
                &layout.track,
                layout.track.height / 2.0,
                theme,
                s,
                opacity,
            );
        }
    }
}
