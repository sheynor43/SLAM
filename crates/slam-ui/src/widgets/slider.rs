//! A slider over a numeric range with a fixed step.

use std::fmt::Write as _;
use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::edit::EditKey;
use super::edit_line::{EditLineView, follow};
use super::focus::push_focus_ring_rounded;
use super::value_edit::ValueEdit;
use super::{Look, TEXT_CAPACITY, draw, push_left};
use crate::anim::{Towards, ease_out_cubic, progress};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Theme, faded};
use slam_render::Color;

/// How many steps a coarse change moves.
pub const COARSE_STEPS: f64 = 10.0;

/// The share of a rate slider's track the "unlimited" end takes, at the far right.
pub const UNLIMITED_SHARE: f64 = 0.064;
/// How near (as a share of the track) a dragged knob has to be to a notch to snap to it.
pub const SNAP_SHARE: f64 = 0.012;

/// A rate slider's scale (ADR-0210, the frame rates): linear from `min` to `max` hertz, with
/// a notch (and a label) at every 1000 Hz; with `unlimited`, a last stop at the far right whose value
/// is 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RateScale {
    pub min: f64,
    pub max: f64,
    /// The lowest rate the arrows, the wheel and a drag reach: below it only typing and
    /// Shift-stepping go (down to `min`).
    pub floor: f64,
    /// The notches, ascending, inside `min..=max`; the knob snaps to them and the arrows step
    /// between them.
    pub notches: &'static [f64],
    /// The rates named under the track; 0 is the unlimited end.
    pub labels: &'static [f64],
    /// The far right is "unlimited", the value 0.
    pub unlimited: bool,
}

impl RateScale {
    fn span(&self) -> f64 {
        if self.unlimited {
            1.0 - UNLIMITED_SHARE
        } else {
            1.0
        }
    }

    /// The share of the track (0 to 1) of `value` hertz; 0 is the unlimited end.
    pub fn fraction_of(&self, value: f64) -> f64 {
        if value <= 0.0 {
            return if self.unlimited { 1.0 } else { 0.0 };
        }
        let v = value.clamp(self.min, self.max);
        (v - self.min) / (self.max - self.min) * self.span()
    }

    /// The value at the share `t` of the track: snapped to a notch (or the unlimited end) when
    /// near one, else a whole number of hertz.
    pub fn value_at(&self, t: f64) -> f64 {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        if self.unlimited && t >= 1.0 - SNAP_SHARE.max(UNLIMITED_SHARE / 2.0) {
            return 0.0;
        }
        let near = self
            .notches
            .iter()
            .copied()
            .map(|stop| (stop, (self.fraction_of(stop) - t).abs()))
            .filter(|(_, d)| *d <= SNAP_SHARE)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((stop, _)) = near {
            return stop;
        }
        let u = (t / self.span()).clamp(0.0, 1.0);
        (self.min + u * (self.max - self.min))
            .round()
            .clamp(self.floor, self.max)
    }

    /// The stops the arrows and the wheel step between: `min`, the notches. (The unlimited end comes after
    /// them.)
    fn stops(&self) -> impl Iterator<Item = f64> + '_ {
        std::iter::once(self.floor).chain(self.notches.iter().copied().filter(|n| *n > self.floor))
    }

    /// The stop after (`up`) or before `value`; the unlimited end is past the last rate.
    pub fn step_notch(&self, value: f64, up: bool) -> f64 {
        let unlimited_end = self.unlimited && value <= 0.0;
        if up {
            if unlimited_end {
                return 0.0;
            }
            match self.stops().find(|n| *n > value) {
                Some(n) => n,
                None if self.unlimited => 0.0,
                None => self.max,
            }
        } else {
            if unlimited_end {
                return self.stops().last().unwrap_or(self.max);
            }
            if value <= self.floor {
                // At or below the floor the arrows stay: only Shift and typing go lower.
                return value;
            }
            self.stops()
                .filter(|n| *n < value)
                .last()
                .unwrap_or(self.floor)
        }
    }

    /// `value` as the scale takes it: 0 for unlimited (where there is one), else a whole
    /// number in range.
    pub fn clean(&self, value: f64) -> f64 {
        if value.is_nan() {
            return self.min;
        }
        if value <= 0.0 {
            return if self.unlimited { 0.0 } else { self.min };
        }
        value.round().clamp(self.min, self.max)
    }

    /// Whether `typed` is a rate the scale takes: 0 for unlimited, or a whole number in range.
    pub fn accepts(&self, typed: f64) -> bool {
        (typed == 0.0 && self.unlimited)
            || (typed.fract() == 0.0 && typed >= self.min && typed <= self.max)
    }
}

/// Cells under a rate slider's track for the rates named there.
pub const RATE_TICK_CELLS: u16 = 3;
/// Cells under it for the line of hint, error or note.
pub const RATE_LINE_CELLS: u16 = 3;

/// What a slider understands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderInput {
    /// One step down (Left arrow).
    Decrease,
    /// One step up (Right arrow).
    Increase,
    /// [`COARSE_STEPS`] steps down (for example Shift + Left).
    DecreaseCoarse,
    /// [`COARSE_STEPS`] steps up.
    IncreaseCoarse,
    /// Exactly one unit down: 1 (1 Hz on a rate slider, 0.01 where the slider's own step is
    /// a fraction), whatever the slider's step or notches are. The arrows and the wheel of an
    /// active slider.
    DecreaseUnit,
    /// One unit up, as [`SliderInput::DecreaseUnit`].
    IncreaseUnit,
    /// Primary button pressed at `x`, `y`: on the track it starts dragging and jumps there.
    PointerPress { x: f32, y: f32 },
    /// Pointer moved; only matters while dragging.
    PointerMove { x: f32, y: f32 },
    /// Primary button released: stops dragging.
    PointerRelease,
    /// Enter: starts typing the value, or commits what is typed.
    Activate,
    /// A typed character while typing the value (see [`ValueEdit::type_char`]).
    Type(char),
    /// Backspace while typing.
    Erase,
    /// Ctrl+Backspace while typing.
    EraseWord,
    /// Escape while typing: drops the typed text.
    Back,
    /// An arrow, Delete, selecting or placing the caret while typing.
    Edit(EditKey),
    /// One step up or down while typing (the Up and Down arrows and the wheel): takes the
    /// number typed so far, steps from it and applies the result at once.
    EditStep { up: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderAction {
    /// The snapped value changed to this.
    Changed(f64),
}

/// Where a slider is: the track on the left, the value text on the right of `bounds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderLayout {
    pub bounds: Rect,
    /// Where the knob's centre travels: the values map onto its width. The line itself is
    /// drawn wider ([`SliderLayout::groove`]).
    pub track: Rect,
    /// The area that starts a drag: the track's width, the whole height of `bounds`.
    pub hit: Rect,
    /// Where the value text goes (right aligned).
    pub value: Rect,
    /// How far the value text stays from the right end of `value`, so it does not touch
    /// the edge of the row's plate.
    pub value_pad: f32,
    pub scale: f32,
}

impl SliderLayout {
    /// `scale` is pixels per reference unit (see [`Theme::scale`]).
    pub fn new(bounds: Rect, theme: &Theme, scale: f32) -> SliderLayout {
        Self::with_value_width(bounds, theme, scale, theme.widget_value_width * scale)
    }

    /// The line as drawn: the track's height over the whole width of `hit`.
    pub fn groove(&self) -> Rect {
        Rect {
            x: self.hit.x,
            width: self.hit.width,
            ..self.track
        }
    }

    pub(crate) fn with_value_width(
        bounds: Rect,
        theme: &Theme,
        scale: f32,
        value_width: f32,
    ) -> Self {
        let value_width = value_width.min(bounds.width.max(0.0));
        let gap = theme.widget_value_gap * scale;
        let reach = (bounds.width - value_width - gap).max(0.0);
        // The knob travels in from both ends by its radius and a little more, so that at
        // the minimum or the maximum it is wholly inside the row's box.
        let inset = (theme.widget_knob_width * 0.5 + KNOB_MARGIN) * scale;
        let track_width = (reach - 2.0 * inset).max(0.0);
        let thickness = theme.widget_track_height * scale;
        SliderLayout {
            bounds,
            track: Rect {
                x: bounds.x + inset.min(reach / 2.0),
                y: bounds.y + (bounds.height - thickness) / 2.0,
                width: track_width,
                height: thickness,
            },
            hit: Rect {
                x: bounds.x,
                y: bounds.y,
                width: reach,
                height: bounds.height,
            },
            value: Rect {
                x: bounds.x + bounds.width - value_width,
                y: bounds.y,
                width: value_width,
                height: bounds.height,
            },
            value_pad: theme.widget_pad * scale,
            scale,
        }
    }
}

/// The room kept beside the knob at either end of the track, reference units.
const KNOB_MARGIN: f32 = 2.0;

/// The height of the chip the value sits in, in reference units.
const CHIP_HEIGHT: f32 = 26.0;

/// A slider's state on the update thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slider {
    min: f64,
    max: f64,
    step: f64,
    value: f64,
    dragging: bool,
    /// The track's left edge and width when the drag began: the drag maps the pointer with
    /// them, so a track that moves or grows under the pointer (the panel following the
    /// interface scale, ADR-0230) does not feed the value back into itself.
    grab: Option<(f32, f32)>,
    /// The value being typed (ADR-0173).
    edit: Option<ValueEdit>,
    /// Typed and set values are kept exact (ADR-0176): not snapped to the step, and a typed
    /// value may lie outside the range, which the owner then widens. Dragging still snaps.
    free: bool,
    /// Whether the slider has keyboard focus (draws the focus ring).
    focused: bool,
    /// The fill's fraction easing to a value set by the keyboard (see [`Slider::input_at`]).
    fill: Towards,
    /// A rate slider's scale: the track is logarithmic with notches.
    rate: Option<RateScale>,
    /// The typed value was out of range and is not applied; the text stays to be fixed.
    invalid: bool,
}

/// The largest magnitude a free slider takes from typing.
pub const FREE_BOUND: f64 = 1.0e9;

impl Slider {
    /// A slider over `min..=max` in steps of `step` (counted from `min`), at `value`
    /// clamped and snapped. A reversed range collapses to `min`; a step that is not a
    /// positive finite number becomes the whole range (or 1 for an empty one).
    pub fn new(min: f64, max: f64, step: f64, value: f64) -> Slider {
        let max = if max >= min { max } else { min };
        let step = if step.is_finite() && step > 0.0 {
            step
        } else if max > min {
            max - min
        } else {
            1.0
        };
        let mut slider = Slider {
            min,
            max,
            step,
            value: min,
            dragging: false,
            grab: None,
            edit: None,
            free: false,
            focused: false,
            fill: Towards::default(),
            rate: None,
            invalid: false,
        };
        slider.value = slider.snap(value);
        slider.fill = Towards::rest(slider.fraction(), 0);
        slider
    }

    /// A rate slider on `scale` at `value` (0 is unlimited where the scale has it). Typed
    /// values are checked against the scale and not applied when they are out of it.
    pub fn rate(scale: RateScale, value: f64) -> Slider {
        let mut slider = Slider::new(scale.min, scale.max, 1.0, scale.min);
        slider.rate = Some(scale);
        slider.value = scale.clean(value);
        slider.fill = Towards::rest(slider.fraction(), 0);
        slider
    }

    /// The scale of a rate slider.
    pub fn rate_scale(&self) -> Option<&RateScale> {
        self.rate.as_ref()
    }

    /// The typed value is out of range and was not applied.
    pub fn is_invalid(&self) -> bool {
        self.invalid
    }

    /// The cells a rate slider takes below its track: the rates named there, and a line while
    /// typing or at the unlimited end. 0 for any other slider.
    pub fn rate_extra_cells(&self) -> u16 {
        match &self.rate {
            None => 0,
            Some(scale) => {
                let line = self.edit.is_some() || (scale.unlimited && self.value <= 0.0);
                RATE_TICK_CELLS + if line { RATE_LINE_CELLS } else { 0 }
            }
        }
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether the slider has keyboard focus (draws the focus ring).
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// The fill's fraction at `now_ns`: easing after a keyboard change made through
    /// [`Slider::input_at`], otherwise [`Slider::fraction`].
    pub fn fill_at(&self, now_ns: u64, slide_ns: u64) -> f32 {
        self.fill
            .shown(self.fraction(), now_ns, slide_ns, ease_out_cubic)
    }

    /// [`Slider::set`] that eases the fill to the new value over `slide_ns`: a reset to
    /// the default.
    pub fn set_at(&mut self, value: f64, now_ns: u64, slide_ns: u64) {
        let from = self.fill_at(now_ns, slide_ns);
        self.set(value);
        self.fill = Towards::rest(from, now_ns);
        self.fill
            .aim(self.fraction(), now_ns, slide_ns, ease_out_cubic);
    }

    /// [`Slider::input`] that eases the fill to a value the keyboard set, over `slide_ns`
    /// (see [`Theme::control_slide_ms`]). Dragging and pointer jumps move the fill at once.
    pub fn input_at(
        &mut self,
        input: SliderInput,
        layout: &SliderLayout,
        now_ns: u64,
        slide_ns: u64,
    ) -> Option<SliderAction> {
        let from = self.fill_at(now_ns, slide_ns);
        let action = self.input(input, layout)?;
        let keyboard = matches!(
            input,
            SliderInput::Decrease
                | SliderInput::Increase
                | SliderInput::DecreaseCoarse
                | SliderInput::IncreaseCoarse
                | SliderInput::DecreaseUnit
                | SliderInput::IncreaseUnit
                | SliderInput::EditStep { .. }
                | SliderInput::Activate
        );
        self.fill = Towards::rest(from, now_ns);
        if keyboard {
            self.fill
                .aim(self.fraction(), now_ns, slide_ns, ease_out_cubic);
        } else {
            self.fill = Towards::rest(self.fraction(), now_ns);
        }
        Some(action)
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    /// Makes typed and set values exact (see the `free` field).
    pub fn with_free(mut self, free: bool) -> Slider {
        self.free = free;
        self
    }

    pub fn is_free(&self) -> bool {
        self.free
    }

    pub fn min(&self) -> f64 {
        self.min
    }

    pub fn max(&self) -> f64 {
        self.max
    }

    pub fn step(&self) -> f64 {
        self.step
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// The value as a fraction of the range, `0.0..=1.0`.
    pub fn fraction(&self) -> f32 {
        if let Some(scale) = &self.rate {
            return scale.fraction_of(self.value) as f32;
        }
        if self.max > self.min {
            (((self.value - self.min) / (self.max - self.min)) as f32).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Sets the value (clamped and snapped) without reporting an action.
    pub fn set(&mut self, value: f64) {
        self.value = if self.free {
            if value.is_nan() {
                self.value
            } else {
                value.clamp(self.min, self.max)
            }
        } else {
            self.snap(value)
        };
    }

    /// `value` clamped to the range and rounded to the nearest step. The grid point is
    /// computed from a whole step count, so no error builds up over repeated steps.
    fn snap(&self, value: f64) -> f64 {
        if value.is_nan() {
            return self.value;
        }
        if let Some(scale) = &self.rate {
            return scale.clean(value);
        }
        let clamped = value.clamp(self.min, self.max);
        let steps = ((clamped - self.min) / self.step).round();
        (self.min + steps * self.step).clamp(self.min, self.max)
    }

    fn change(&mut self, value: f64) -> Option<SliderAction> {
        let snapped = self.snap(value);
        if snapped == self.value {
            return None;
        }
        self.value = snapped;
        Some(SliderAction::Changed(snapped))
    }

    fn at_pointer(&mut self, x: f32, track: (f32, f32)) -> Option<SliderAction> {
        let width = f64::from(track.1);
        let t = if width > 0.0 {
            ((f64::from(x) - f64::from(track.0)) / width).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Some(scale) = self.rate {
            return self.change(scale.value_at(t));
        }
        self.change(self.min + t * (self.max - self.min))
    }

    /// Digits after the point that tell the steps apart.
    fn decimals(&self) -> usize {
        // A free slider shows what was typed: three digits cover the rows' construction step.
        let mut decimals = 0;
        let mut scaled = self.step;
        while decimals < 6 && (scaled - scaled.round()).abs() > 1e-9 {
            scaled *= 10.0;
            decimals += 1;
        }
        if self.free { decimals.max(3) } else { decimals }
    }

    /// Whether the value is being typed.
    pub fn is_editing(&self) -> bool {
        self.edit.is_some()
    }

    /// The text being typed, if any.
    pub fn edit_text(&self) -> Option<&str> {
        self.edit.as_ref().map(ValueEdit::as_str)
    }

    /// The value being typed, with its caret and selection.
    pub fn edit(&self) -> Option<&ValueEdit> {
        self.edit.as_ref()
    }

    /// Pastes `text` into the value being typed (what is no part of a number is left out).
    /// Returns whether the text changed.
    pub fn paste_edit(&mut self, text: &str) -> bool {
        let done = self.edit.as_mut().is_some_and(|e| e.paste(text));
        if done {
            self.invalid = false;
        }
        done
    }

    /// Starts typing the value, showing the current one (the first key replaces it).
    pub fn begin_edit(&mut self) {
        self.dragging = false;
        self.grab = None;
        self.invalid = false;
        self.edit = Some(ValueEdit::of_value(self.value, self.decimals()));
    }

    /// Ends the typing, dropping the text.
    pub fn cancel_edit(&mut self) {
        self.edit = None;
        self.invalid = false;
    }

    /// Ends the typing and takes the number typed, clamped to the range and snapped to the
    /// step; text that is no number leaves the value alone.
    pub fn commit_edit(&mut self) -> Option<SliderAction> {
        let edit = self.edit.take()?;
        let typed = edit.parse()?;
        if let Some(scale) = self.rate {
            if !scale.accepts(typed) {
                // Out of range: not applied, the text stays to be fixed.
                self.edit = Some(edit);
                self.invalid = true;
                return None;
            }
            self.invalid = false;
            return self.change(typed);
        }
        if self.free {
            let typed = typed.clamp(-FREE_BOUND, FREE_BOUND);
            if typed == self.value {
                return None;
            }
            self.value = typed;
            return Some(SliderAction::Changed(typed));
        }
        self.change(typed)
    }

    /// Steps the value being typed; the new one stands in the field, still being typed. A
    /// text that is no number, or one out of range, steps from the slider's value.
    fn step_edit(&mut self, up: bool) -> Option<SliderAction> {
        let before = self.value;
        let typed = self.edit.as_ref().and_then(ValueEdit::parse);
        self.edit = None;
        self.invalid = false;
        if let Some(typed) = typed.filter(|v| (self.min..=self.max).contains(v)) {
            self.set(typed);
        }
        let none = SliderLayout::new(Rect::default(), &Theme::default(), 1.0);
        let step = if up {
            SliderInput::Increase
        } else {
            SliderInput::Decrease
        };
        self.input(step, &none);
        self.edit = Some(ValueEdit::of_value(self.value, self.decimals()));
        (self.value != before).then_some(SliderAction::Changed(self.value))
    }

    /// Applies `input`; `layout` places the track for pointer input. Does not allocate.
    pub fn input(&mut self, input: SliderInput, layout: &SliderLayout) -> Option<SliderAction> {
        if let Some(edit) = &mut self.edit {
            match input {
                SliderInput::Type(c) => {
                    edit.type_char(c);
                    self.invalid = false;
                    return None;
                }
                SliderInput::Erase => {
                    edit.erase();
                    self.invalid = false;
                    return None;
                }
                SliderInput::EraseWord => {
                    edit.erase_all();
                    self.invalid = false;
                    return None;
                }
                SliderInput::Back => {
                    self.edit = None;
                    self.invalid = false;
                    return None;
                }
                SliderInput::Edit(key) => {
                    edit.edit(key);
                    self.invalid = false;
                    return None;
                }
                SliderInput::Activate => return self.commit_edit(),
                SliderInput::EditStep { up } => return self.step_edit(up),
                // A press on the value text keeps typing; elsewhere it ends the typing and
                // goes on as a press.
                SliderInput::PointerPress { x, y } => {
                    if layout.value.contains(x, y) {
                        return None;
                    }
                    let committed = self.commit_edit();
                    if self.edit.is_some() {
                        // An out-of-range number: the press drops it.
                        self.cancel_edit();
                    }
                    return self.input(input, layout).or(committed);
                }
                SliderInput::PointerMove { .. }
                | SliderInput::PointerRelease
                | SliderInput::Decrease
                | SliderInput::Increase
                | SliderInput::DecreaseUnit
                | SliderInput::IncreaseUnit
                | SliderInput::DecreaseCoarse
                | SliderInput::IncreaseCoarse => return None,
            }
        }
        match input {
            SliderInput::Activate => {
                self.begin_edit();
                None
            }
            SliderInput::Type(_)
            | SliderInput::Erase
            | SliderInput::EraseWord
            | SliderInput::Edit(_)
            | SliderInput::EditStep { .. }
            | SliderInput::Back => None,
            // A rate slider's arrows go from notch to notch, Shift by one hertz.
            SliderInput::Decrease | SliderInput::Increase if self.rate.is_some() => {
                let scale = self.rate?;
                self.change(scale.step_notch(self.value, matches!(input, SliderInput::Increase)))
            }
            SliderInput::DecreaseCoarse | SliderInput::IncreaseCoarse if self.rate.is_some() => {
                let scale = self.rate?;
                let up = matches!(input, SliderInput::IncreaseCoarse);
                if self.value <= 0.0 {
                    // From unlimited, one hertz down is the top rate; up stays.
                    return if up { None } else { self.change(scale.max) };
                }
                self.change(self.value + if up { 1.0 } else { -1.0 })
            }
            SliderInput::DecreaseUnit | SliderInput::IncreaseUnit => {
                let up = matches!(input, SliderInput::IncreaseUnit);
                if let Some(scale) = self.rate {
                    if self.value <= 0.0 {
                        // From unlimited, one hertz down is the top rate; up stays.
                        return if up { None } else { self.change(scale.max) };
                    }
                    return self.change(self.value + if up { 1.0 } else { -1.0 });
                }
                let unit = if self.step < 1.0 { 0.01 } else { 1.0 };
                let target = (self.value + if up { unit } else { -unit }).clamp(self.min, self.max);
                // The value is exact to a hundredth: no float dust, no snapping to the step.
                let exact = (target * 100.0).round() / 100.0;
                if exact == self.value {
                    return None;
                }
                self.value = exact;
                Some(SliderAction::Changed(exact))
            }
            SliderInput::Decrease => self.change(self.value - self.step),
            SliderInput::Increase => self.change(self.value + self.step),
            SliderInput::DecreaseCoarse => self.change(self.value - COARSE_STEPS * self.step),
            SliderInput::IncreaseCoarse => self.change(self.value + COARSE_STEPS * self.step),
            SliderInput::PointerPress { x, y } => {
                if layout.value.contains(x, y) {
                    // A press on the value text types the value.
                    self.begin_edit();
                    None
                } else if layout.hit.contains(x, y) {
                    self.dragging = true;
                    let track = (layout.track.x, layout.track.width);
                    self.grab = Some(track);
                    self.at_pointer(x, track)
                } else {
                    None
                }
            }
            SliderInput::PointerMove { x, .. } => {
                if self.dragging {
                    let track = self.grab.unwrap_or((layout.track.x, layout.track.width));
                    self.at_pointer(x, track)
                } else {
                    None
                }
            }
            SliderInput::PointerRelease => {
                self.dragging = false;
                self.grab = None;
                None
            }
        }
    }
}

/// Glyphs a value text can contain, requested up front so that a changing value never
/// meets a glyph that was not asked for.
const VALUE_CHARS: &str = "0123456789.-";

/// The localised texts of a rate slider's lines.
#[derive(Clone, Debug, Default)]
pub struct RateTexts {
    /// The mark of the unlimited end under the track ("∞").
    pub infinity: String,
    /// While typing, the key hints: a key and what it does, over and over ("Enter", "apply",
    /// "Esc", "cancel", and "0", "unlimited" where there is such an end).
    pub hints: Vec<String>,
    /// An out-of-range number: "From 1 to 8000 Hz".
    pub error: String,
    /// At the unlimited end: what it costs.
    pub note: String,
}

/// A rate slider's extra texts, laid out.
struct RateLines {
    labels: Vec<(f64, Line)>,
    hint_keys: Vec<Line>,
    hint_texts: Vec<Line>,
    error: Line,
    note: Line,
}

/// The draw side of [`Slider`]. The value text is formatted into a reserved buffer with a
/// fixed number of decimals and laid out again only when the value changes.
pub struct SliderView {
    /// How much of itself a disabled slider shows, 1 when enabled: the knob stays opaque, a
    /// dimmer colour, so that the track does not show through it.
    dim: f32,
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    decimals: usize,
    /// Drop trailing zeros and a bare point, as `0.##` does.
    trim_zeros: bool,
    unit: String,
    /// Shown instead of the value and the unit at zero; empty shows the number.
    zero_text: String,
    /// The value `value_line` shows (as bits, so that NaN-free comparison is exact).
    shown: Option<u64>,
    value_line: Line,
    charset: Line,
    /// The text being typed, laid out, and what it did last (the caret's blink).
    edit_line: EditLineView,
    /// Where the typed text is scrolled to in its chip, pixels.
    edit_scroll: f32,
    edit_type: crate::typing::TypeFeedback,
    editing: bool,
    /// How far the knob is grabbed, 0 to 1: its ring shows.
    grab: Towards,
    was_dragging: bool,
    /// When the knob was last let go, if it was: the value chip pops after it.
    released_ns: Option<u64>,
    /// Where the fill was last frame and when, and how fast it moves (track widths a
    /// second, smoothed): a dragged knob stretches along its motion (ADR-0249).
    last_fill: Option<(f32, u64)>,
    speed: f32,
    /// The rates named under a rate slider's track and its lines.
    rate: Option<RateLines>,
}

impl std::fmt::Debug for SliderView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SliderView")
            .field("value", &self.value_line.text)
            .finish_non_exhaustive()
    }
}

/// The least room between two rates named under the track.
const RATE_LABEL_GAP: f32 = 12.0;

impl SliderView {
    /// Goes on with the motion of the view this one takes the place of.
    pub(crate) fn carry_motion(&mut self, old: &SliderView) {
        self.grab = old.grab;
        self.released_ns = old.released_ns;
        self.last_fill = old.last_fill;
        self.speed = old.speed;
        self.was_dragging = old.was_dragging;
    }

    /// `decimals` digits after the point and `unit` (localised, may be empty; shown after
    /// the number as given, so include a leading space if wanted). Lays the texts out once:
    /// call it off the hot paths.
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        decimals: usize,
        unit: &str,
    ) -> SliderView {
        let mut value_line = Line::new("");
        value_line.text.reserve(TEXT_CAPACITY);
        let mut charset = Line::new(VALUE_CHARS);
        charset.text.push_str(unit);
        let mut view = SliderView {
            dim: 1.0,
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 1.0,
            decimals,
            trim_zeros: false,
            unit: unit.to_owned(),
            zero_text: String::new(),
            shown: None,
            value_line,
            charset,
            edit_line: EditLineView::new(),
            edit_scroll: 0.0,
            edit_type: crate::typing::TypeFeedback::new(),
            editing: false,
            grab: Towards::default(),
            last_fill: None,
            speed: 0.0,
            was_dragging: false,
            released_ns: None,
            rate: None,
            theme,
        };
        view.lay_out_charset();
        view
    }

    /// Makes the view a rate slider's: the rates of `scale`'s labels under the track, and the
    /// lines of `texts` under them. Lays the texts out: call it off the hot paths.
    /// Shows the slider dimmed (`dim` 0 to 1) without making its knob see-through.
    pub fn set_dim(&mut self, dim: f32) {
        self.dim = dim.clamp(0.0, 1.0);
    }

    pub fn with_rate(mut self, scale: &RateScale, texts: &RateTexts) -> SliderView {
        let labels = scale
            .labels
            .iter()
            .map(|hz| {
                let text = if *hz <= 0.0 {
                    texts.infinity.clone()
                } else {
                    format!("{hz}")
                };
                (*hz, Line::new(&text))
            })
            .collect();
        self.rate = Some(RateLines {
            labels,
            hint_keys: texts
                .hints
                .iter()
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            hint_texts: texts
                .hints
                .iter()
                .skip(1)
                .step_by(2)
                .map(|t| Line::new(t))
                .collect(),
            error: Line::new(&texts.error),
            note: Line::new(&texts.note),
        });
        self.lay_out_charset();
        self
    }

    /// Shows the value without trailing zeros (`1`, `1.5`, `2.25` for two decimals), as
    /// lazer's `0.##` format.
    pub fn trimmed(mut self) -> SliderView {
        self.trim_zeros = true;
        self
    }

    /// Shows `text` (localised) instead of the value and the unit when the value is zero,
    /// as lazer's "Disabled" of the hitsound stereo separation. Empty shows the number.
    pub fn with_zero_text(mut self, text: &str) -> SliderView {
        self.zero_text = text.to_owned();
        self.charset.text.push_str(text);
        self.lay_out_charset();
        // Grow the value line to hold the zero text, so that showing it later in a frame
        // does not allocate.
        self.value_line.text.clear();
        self.value_line.text.reserve(text.len());
        self.value_line.text.push_str(text);
        let face = self.theme.value_face(self.scale);
        self.type_setter.lay_out_face(&mut self.value_line, face);
        self.shown = None;
        self
    }

    fn lay_out_charset(&mut self) {
        let face = self.theme.value_face(self.scale);
        self.type_setter.lay_out_face(&mut self.charset, face);
        if let Some(rate) = &mut self.rate {
            let note = self.theme.note_face(self.scale);
            for (hz, line) in &mut rate.labels {
                let face = if *hz <= 0.0 {
                    self.theme
                        .regular_face(self.theme.section_text_size * self.scale)
                } else {
                    note
                };
                self.type_setter.lay_out_face(line, face);
            }
            for line in rate
                .hint_keys
                .iter_mut()
                .chain(&mut rate.hint_texts)
                .chain([&mut rate.error, &mut rate.note])
            {
                self.type_setter.lay_out_face(line, note);
            }
        }
    }

    /// Asks `glyphs` for every glyph a value can show. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.charset
            .layout
            .glyphs()
            .iter()
            .chain(self.value_line.layout.glyphs())
            .chain(self.rate.iter().flat_map(|rate| {
                rate.labels
                    .iter()
                    .map(|(_, l)| l)
                    .chain(&rate.hint_keys)
                    .chain(&rate.hint_texts)
                    .chain([&rate.error, &rate.note])
                    .flat_map(|l| l.layout.glyphs())
            }))
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    fn update_text(&mut self, value: f64) {
        let bits = value.to_bits();
        if self.shown == Some(bits) {
            return;
        }
        self.shown = Some(bits);
        self.value_line.text.clear();
        if value == 0.0 && !self.zero_text.is_empty() {
            self.value_line.text.push_str(&self.zero_text);
            let face = self.theme.value_face(self.scale);
            self.type_setter.lay_out_face(&mut self.value_line, face);
            return;
        }
        let _ = write!(
            self.value_line.text,
            "{value:.decimals$}",
            decimals = self.decimals
        );
        if self.trim_zeros && self.value_line.text.contains('.') {
            let kept = self
                .value_line
                .text
                .trim_end_matches('0')
                .trim_end_matches('.');
            let len = kept.len();
            self.value_line.text.truncate(len);
        }
        self.value_line.text.push_str(&self.unit);
        let face = self.theme.value_face(self.scale);
        self.type_setter.lay_out_face(&mut self.value_line, face);
    }

    pub(crate) fn value_line(&mut self, value: f64, scale: f32) -> &Line {
        if scale != self.scale {
            self.scale = scale;
            self.shown = None;
            self.lay_out_charset();
        }
        self.update_text(value);
        &self.value_line
    }

    /// A rate slider's rates under the track and the line under them.
    #[allow(clippy::too_many_arguments)]
    fn push_rate_lines(
        &self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        slider: &Slider,
        layout: &SliderLayout,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let (Some(rate), Some(scale)) = (&self.rate, slider.rate_scale()) else {
            return;
        };
        let theme = &self.theme;
        let s = layout.scale;
        let row = layout.bounds.y + layout.bounds.height + 3.0 * s;
        // Right to left: a rate whose name would run into the one after it is left out; the
        // unlimited mark stands just past the track's end.
        let mut next_left = f32::INFINITY;
        for (hz, line) in rate.labels.iter().rev() {
            let w = line.layout.width();
            let x = if *hz <= 0.0 {
                layout.track.x + layout.track.width + 3.0 * s
            } else {
                let centre = layout.track.x + layout.track.width * scale.fraction_of(*hz) as f32;
                (centre - w / 2.0).clamp(layout.bounds.x, layout.bounds.x + layout.bounds.width - w)
            };
            if x + w + RATE_LABEL_GAP * s > next_left {
                continue;
            }
            next_left = x;
            let label_h = rate.labels.first().map_or(0.0, |(_, l)| l.layout.height());
            let at = Rect {
                x,
                y: row + (label_h - line.layout.height()) / 2.0,
                width: w,
                height: line.layout.height(),
            };
            push_left(
                text,
                line,
                &at,
                0.0,
                faded(theme.disabled_text, opacity),
                glyphs,
                theme,
            );
        }
        let label_h = rate
            .labels
            .first()
            .map_or(0.0, |(_, line)| line.layout.height());
        let below = row + label_h + 6.0 * s;
        let (line, colour) = if slider.is_editing() && slider.is_invalid() {
            (&rate.error, theme.error)
        } else if slider.is_editing() {
            // The keys on plates, as every hint row has them.
            if theme.hotkey_hints {
                let small = theme.widget_pad * s / 2.0;
                let mut x = layout.bounds.x;
                for (key, what) in rate.hint_keys.iter().zip(&rate.hint_texts) {
                    let plate = Rect {
                        x,
                        y: below,
                        width: key.layout.width() + 2.0 * small,
                        height: key.layout.height() + small,
                    };
                    draw(
                        shapes,
                        white,
                        &plate,
                        faded(theme.bg[3], opacity),
                        Look::Round,
                        theme,
                        s,
                    );
                    push_left(
                        text,
                        key,
                        &plate,
                        small,
                        faded(theme.text, opacity),
                        glyphs,
                        theme,
                    );
                    x += plate.width + small;
                    let label = Rect {
                        x,
                        width: what.layout.width(),
                        ..plate
                    };
                    push_left(
                        text,
                        what,
                        &label,
                        0.0,
                        faded(theme.disabled_text, opacity),
                        glyphs,
                        theme,
                    );
                    x += label.width + theme.widget_pad * s;
                }
            }
            return;
        } else if scale.unlimited && slider.value() <= 0.0 {
            (&rate.note, theme.disabled_text)
        } else {
            return;
        };
        let at = Rect {
            x: layout.bounds.x,
            y: below,
            width: layout.bounds.width,
            height: line.layout.height(),
        };
        push_left(text, line, &at, 0.0, faded(colour, opacity), glyphs, theme);
    }

    /// How lit the value chip is at `now_ns` after the knob was let go, 0 to 1 (see
    /// [`Theme::slider_chip_ms`]).
    pub(crate) fn chip_lit(&self, now_ns: u64) -> f32 {
        self.released_ns.map_or(0.0, |released| {
            let start = released + Theme::ns(self.theme.slider_chip_delay_ms);
            if now_ns < start {
                0.0
            } else {
                1.0 - ease_out_cubic(progress(
                    start,
                    now_ns,
                    Theme::ns(self.theme.slider_chip_ms),
                ))
            }
        })
    }

    /// Writes the slider into `shapes` and its value text into `text`. Allocation-free once
    /// warm and once the batches have room.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        slider: &Slider,
        layout: &SliderLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        let theme = self.theme;
        self.push_themed(
            shapes, text, glyphs, slider, layout, opacity, white, now_ns, &theme, true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_themed(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        slider: &Slider,
        layout: &SliderLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
        theme: &Theme,
        rate_captions: bool,
    ) {
        let text_scale = value_scale(layout.scale, theme, &self.theme);
        if text_scale != self.scale {
            self.scale = text_scale;
            self.shown = None;
            self.lay_out_charset();
        }
        self.update_text(slider.value);
        let s = layout.scale;
        let knob_opacity = opacity;
        let opacity = opacity * self.dim;
        // The line is drawn across the whole reach, so it starts where the name does; the
        // knob travels within `layout.track`, so that it does not stick out.
        let groove = layout.groove();
        let track = faded(theme.bg[3], opacity);
        draw(shapes, white, &groove, track, Look::Pill, theme, s);
        if let Some(scale) = slider.rate_scale() {
            // The notches: thin marks across the track.
            let tick_w = (1.5 * s).max(1.0);
            let tick_h = layout.track.height * 2.6;
            let stops = scale
                .notches
                .iter()
                .copied()
                .chain(scale.unlimited.then_some(0.0));
            for stop in stops {
                let x = layout.track.x + layout.track.width * scale.fraction_of(stop) as f32;
                let tick = Rect {
                    x: x - tick_w / 2.0,
                    y: layout.track.y + (layout.track.height - tick_h) / 2.0,
                    width: tick_w,
                    height: tick_h,
                };
                draw(
                    shapes,
                    white,
                    &tick,
                    faded(theme.disabled_text, opacity * 0.55),
                    Look::Plain,
                    theme,
                    s,
                );
            }
        }
        let fraction = slider.fill_at(now_ns, Theme::ns(theme.control_slide_ms));
        let knob_x = layout.track.x + layout.track.width * fraction;
        let filled = Rect {
            width: (knob_x - groove.x).max(0.0),
            ..groove
        };
        let accent = faded(theme.primary, opacity);
        draw(shapes, white, &filled, accent, Look::Pill, theme, s);
        // Grabbed: the knob grows a little and a ring grows around it; dragged, it stretches
        // along its motion and settles back as it stops (ADR-0249). On release the value
        // chip pops, lights up in the accent, then settles (ADR-0210).
        let grab_ns = Theme::ns(theme.slider_grab_ms);
        let dragging = slider.is_dragging();
        self.grab.aim(
            f32::from(u8::from(dragging)),
            now_ns,
            grab_ns,
            ease_out_cubic,
        );
        if self.was_dragging && !dragging {
            self.released_ns = Some(now_ns);
        }
        self.was_dragging = dragging;
        let grab = self.grab.at(now_ns, grab_ns, ease_out_cubic);
        if let Some((was, at)) = self.last_fill
            && now_ns > at
        {
            let dt = (now_ns - at) as f32 / 1e9;
            let moving = (fraction - was) / dt;
            // Eased towards the motion over about 60 ms, so a frame's jitter does not show.
            let k = (dt / 0.06).min(1.0);
            self.speed += (moving - self.speed) * k;
        }
        self.last_fill = Some((fraction, now_ns));
        let stretch = if dragging {
            (self.speed.abs() * 0.12).min(0.45)
        } else {
            0.0
        };
        let grow = 1.0 + 0.2 * grab;
        let knob = (
            theme.widget_knob_width * layout.scale * grow * (1.0 + stretch),
            theme.widget_knob_height * layout.scale * grow * (1.0 - 0.35 * stretch),
        );
        let knob = Rect {
            x: knob_x - knob.0 / 2.0,
            y: layout.bounds.y + (layout.bounds.height - knob.1) / 2.0,
            width: knob.0,
            height: knob.1,
        };
        if grab > 0.0 {
            let grow = knob.height * 0.5 * grab;
            let ring = Rect {
                x: knob.x + knob.width / 2.0 - knob.height / 2.0 - grow,
                y: knob.y - grow,
                width: knob.height + 2.0 * grow,
                height: knob.height + 2.0 * grow,
            };
            draw(
                shapes,
                white,
                &ring,
                faded(
                    Color {
                        a: 0.35,
                        ..theme.primary
                    },
                    opacity * grab,
                ),
                Look::Pill,
                theme,
                s,
            );
        }
        draw(
            shapes,
            white,
            &knob,
            faded(
                super::button::mix(theme.bg[1], theme.text, self.dim),
                knob_opacity,
            ),
            Look::Pill,
            theme,
            s,
        );
        if slider.focused {
            push_focus_ring_rounded(
                shapes,
                white,
                &knob,
                knob.width.min(knob.height) / 2.0,
                theme,
                s,
                opacity,
            );
        }
        // The value in a rounded chip, centred in it.
        let chip_height = (CHIP_HEIGHT * s).min(layout.value.height);
        let chip = Rect {
            y: layout.value.y + (layout.value.height - chip_height) / 2.0,
            height: chip_height,
            ..layout.value
        };
        let typed = slider.edit_text();
        let chip_fill = if typed.is_some() {
            theme.button_hover_fill
        } else {
            theme.button_fill
        };
        let chip_fill = if slider.is_invalid() {
            super::button::mix(chip_fill, theme.error, 0.45)
        } else {
            chip_fill
        };
        if rate_captions {
            self.push_rate_lines(shapes, text, glyphs, slider, layout, opacity, white);
        }
        let lit = self.chip_lit(now_ns);
        let pop = 1.0 + theme.slider_chip_pop * lit;
        let popped = Rect {
            x: chip.x + chip.width * (1.0 - pop) / 2.0,
            y: chip.y + chip.height * (1.0 - pop) / 2.0,
            width: chip.width * pop,
            height: chip.height * pop,
        };
        draw(
            shapes,
            white,
            &popped,
            faded(super::button::mix(chip_fill, theme.primary, lit), opacity),
            Look::Radius(crate::theme::SETTINGS_PLATE_RADIUS),
            theme,
            s,
        );
        let Some(typed) = typed else {
            self.editing = false;
            let room = (chip.width - self.value_line.layout.width()) / 2.0;
            push_left(
                text,
                &self.value_line,
                &chip,
                room.max(0.0),
                faded(theme.text, opacity),
                glyphs,
                theme,
            );
            return;
        };
        // Typing the value: the typed text in the chip with its selection and caret.
        if !self.editing {
            self.editing = true;
            self.edit_type = crate::typing::TypeFeedback::new();
            self.edit_type.reset(now_ns);
            self.edit_scroll = 0.0;
        }
        self.edit_type.observe(typed, now_ns);
        let face = theme.value_face(layout.scale);
        self.edit_line.sync(&mut self.type_setter, face, typed);
        let selection = slider.edit().map(|e| *e.selection()).unwrap_or_default();
        let window = Rect {
            x: layout.value.x + layout.value_pad,
            width: (layout.value.width - 2.0 * layout.value_pad).max(0.0),
            ..layout.value
        };
        let stops = self.edit_line.stops();
        // The text sits at the chip's right end while it fits, and scrolls to the caret
        // when it does not.
        self.edit_scroll = follow(
            self.edit_scroll,
            stops.x(selection.head()),
            stops.width(),
            window.width,
            2.0 * s,
        );
        let spare = (window.width - stops.width()).max(0.0);
        let scroll = if spare > 0.0 {
            -spare
        } else {
            self.edit_scroll
        };
        let height = self.edit_line.line.layout.height();
        // The value being edited is always in use.
        let caret_alpha = self.edit_type.caret_alpha(now_ns, theme, true);
        self.edit_line.push(
            shapes,
            text,
            glyphs,
            white,
            theme,
            &window,
            layout.value.y + (layout.value.height - height) / 2.0,
            scroll,
            &selection,
            faded(theme.text, opacity),
            Some(caret_alpha),
            opacity,
            s,
        );
    }
}

/// The scale a view made with `own` lays its value out at, to draw it in `caller`'s size:
/// laid out at that size rather than resampled.
fn value_scale(layout_scale: f32, caller: &Theme, own: &Theme) -> f32 {
    layout_scale * caller.value_text_size / own.value_text_size
}

#[cfg(test)]
mod view_tests {
    use super::*;

    fn shown(view: &mut SliderView, value: f64) -> String {
        view.update_text(value);
        view.value_line.text.clone()
    }

    #[test]
    fn the_value_is_laid_out_at_the_callers_size() {
        let own = Theme::default();
        let smaller = Theme {
            value_text_size: own.value_text_size * 0.75,
            ..own
        };
        assert_eq!(value_scale(2.0, &own, &own), 2.0);
        assert_eq!(value_scale(2.0, &smaller, &own), 1.5);
    }

    #[test]
    fn a_fixed_view_keeps_its_zeros() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut view = SliderView::new(registry, Theme::default(), 2, "x");
        assert_eq!(shown(&mut view, 1.0), "1.00x");
        assert_eq!(shown(&mut view, 1.5), "1.50x");
    }

    #[test]
    fn a_trimmed_view_drops_trailing_zeros_like_the_0_dot_hash_format() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut view = SliderView::new(registry, Theme::default(), 2, "x").trimmed();
        assert_eq!(shown(&mut view, 1.0), "1x");
        assert_eq!(shown(&mut view, 1.5), "1.5x");
        assert_eq!(shown(&mut view, 2.25), "2.25x");
        assert_eq!(shown(&mut view, 10.0), "10x");
        assert_eq!(shown(&mut view, 0.1), "0.1x");
        assert_eq!(shown(&mut view, 0.0), "0x");
    }

    #[test]
    fn a_zero_text_replaces_the_value_and_unit_at_zero_only() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut view = SliderView::new(registry, Theme::default(), 0, "%").with_zero_text("Off");
        assert_eq!(shown(&mut view, 0.0), "Off");
        assert_eq!(shown(&mut view, 20.0), "20%");
        assert_eq!(shown(&mut view, 0.0), "Off");
    }

    #[test]
    fn a_trimmed_view_without_decimals_keeps_whole_numbers() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut view = SliderView::new(registry, Theme::default(), 0, "").trimmed();
        assert_eq!(shown(&mut view, 100.0), "100");
        assert_eq!(shown(&mut view, 0.0), "0");
    }
}

#[cfg(test)]
mod rate_tests {
    use super::*;

    const NOTCHES: [f64; 8] = [
        1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0,
    ];
    const DRAW: RateScale = RateScale {
        min: 1.0,
        max: 8000.0,
        floor: 60.0,
        notches: &NOTCHES,
        labels: &[
            1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0, 0.0,
        ],
        unlimited: true,
    };
    const UPDATE: RateScale = RateScale {
        min: 1.0,
        max: 8000.0,
        floor: 1000.0,
        notches: &NOTCHES,
        labels: &NOTCHES,
        unlimited: false,
    };

    fn layout() -> SliderLayout {
        SliderLayout::new(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 600.0,
                height: 40.0,
            },
            &Theme::default(),
            1.0,
        )
    }

    fn type_in(slider: &mut Slider, text: &str) -> Option<SliderAction> {
        let l = layout();
        slider.input(SliderInput::Activate, &l);
        for c in text.chars() {
            slider.input(SliderInput::Type(c), &l);
        }
        slider.input(SliderInput::Activate, &l)
    }

    #[test]
    fn the_mapping_is_linear_and_ends_at_the_unlimited_stop() {
        // A drag never goes below the floor (60): 1 and 7 are typed or Shift-stepped.
        for hz in [60.0, 144.0, 700.0, 1000.0, 4500.0, 8000.0] {
            let t = DRAW.fraction_of(hz);
            // Off the notches the value comes back whole; on them, the notch.
            assert_eq!(DRAW.value_at(t), hz, "{hz} at {t}");
        }
        assert_eq!(DRAW.fraction_of(1.0), 0.0);
        assert_eq!(DRAW.value_at(0.0), 60.0);
        assert!((DRAW.fraction_of(8000.0) - (1.0 - UNLIMITED_SHARE)).abs() < 1e-9);
        // Equal steps of hertz are equal steps of the track.
        let step = DRAW.fraction_of(2000.0) - DRAW.fraction_of(1000.0);
        let next = DRAW.fraction_of(3000.0) - DRAW.fraction_of(2000.0);
        assert!((step - next).abs() < 1e-9);
        assert_eq!(DRAW.fraction_of(0.0), 1.0);
        assert_eq!(DRAW.value_at(1.0), 0.0, "the far right is unlimited");
        // Without it the whole track is rates.
        assert_eq!(UPDATE.fraction_of(8000.0), 1.0);
        assert_eq!(UPDATE.value_at(1.0), 8000.0);
        assert_eq!(UPDATE.value_at(0.0), 1000.0, "the update rate's floor");
    }

    #[test]
    fn the_knob_snaps_to_a_thousand_when_near_and_is_free_between() {
        let near = DRAW.fraction_of(3000.0) + SNAP_SHARE / 2.0;
        assert_eq!(DRAW.value_at(near), 3000.0);
        // Between two notches, away from both: a plain whole number of hertz.
        let free = DRAW.value_at((DRAW.fraction_of(3000.0) + DRAW.fraction_of(4000.0)) / 2.0);
        assert!(
            free > 3000.0 && free < 4000.0 && free.fract() == 0.0,
            "{free}"
        );
        // The low rates are free, too: near the start nothing snaps.
        let low = DRAW.value_at(DRAW.fraction_of(144.0));
        assert_eq!(low, 144.0);
    }

    #[test]
    fn the_arrows_step_by_a_thousand_and_shift_by_one_hertz() {
        let l = layout();
        let mut s = Slider::rate(DRAW, 144.0);
        // From between notches, the next notch.
        s.input(SliderInput::Increase, &l);
        assert_eq!(s.value(), 1000.0);
        s.input(SliderInput::Increase, &l);
        assert_eq!(s.value(), 2000.0);
        s.input(SliderInput::Decrease, &l);
        assert_eq!(s.value(), 1000.0);
        s.input(SliderInput::IncreaseCoarse, &l);
        assert_eq!(s.value(), 1001.0);
        s.input(SliderInput::Decrease, &l);
        assert_eq!(s.value(), 1000.0);
        s.input(SliderInput::DecreaseCoarse, &l);
        assert_eq!(s.value(), 999.0);
        s.input(SliderInput::Increase, &l);
        assert_eq!(s.value(), 1000.0);
        // Below the first notch the floor is the stop, and the arrows stay there.
        s.input(SliderInput::Decrease, &l);
        assert_eq!(s.value(), 60.0);
        assert!(s.input(SliderInput::Decrease, &l).is_none());
        // Shift goes below it; a drag to the far left stops at the floor.
        s.input(SliderInput::DecreaseCoarse, &l);
        assert_eq!(s.value(), 59.0);
        s.input(SliderInput::PointerPress { x: 0.0, y: 20.0 }, &l);
        assert_eq!(s.value(), 60.0);
        s.input(SliderInput::PointerRelease, &l);
        // Past the top rate is unlimited; back from it is the top rate.
        let mut top = Slider::rate(DRAW, 8000.0);
        top.input(SliderInput::Increase, &l);
        assert_eq!(top.value(), 0.0);
        top.input(SliderInput::Increase, &l);
        assert_eq!(top.value(), 0.0);
        top.input(SliderInput::Decrease, &l);
        assert_eq!(top.value(), 8000.0);
        // Without unlimited the top is the end.
        let mut update = Slider::rate(UPDATE, 8000.0);
        assert!(update.input(SliderInput::Increase, &l).is_none());
        update.input(SliderInput::Decrease, &l);
        assert_eq!(update.value(), 7000.0);
        // 1000 is the coarse minimum of the update rate.
        let mut low = Slider::rate(UPDATE, 1000.0);
        assert!(low.input(SliderInput::Decrease, &l).is_none());
        assert_eq!(low.value(), 1000.0);
    }

    #[test]
    fn typed_values_are_applied_in_range_and_kept_for_fixing_out_of_it() {
        let mut s = Slider::rate(DRAW, 240.0);
        assert_eq!(type_in(&mut s, "750"), Some(SliderAction::Changed(750.0)));
        assert!(!s.is_editing() && !s.is_invalid());
        // 0 is unlimited for frame rates.
        assert_eq!(type_in(&mut s, "0"), Some(SliderAction::Changed(0.0)));
        // Out of range: not applied, the text stays and the slider says so.
        assert_eq!(type_in(&mut s, "9000"), None);
        assert!(s.is_editing() && s.is_invalid());
        assert_eq!(s.value(), 0.0);
        // Typing again clears the complaint; Escape drops the edit.
        s.input(SliderInput::Erase, &layout());
        assert!(!s.is_invalid());
        s.input(SliderInput::Back, &layout());
        assert!(!s.is_editing());
        // The update rate has no 0.
        let mut update = Slider::rate(UPDATE, 1000.0);
        assert_eq!(type_in(&mut update, "0"), None);
        assert!(update.is_invalid());
        update.input(SliderInput::Back, &layout());
        assert_eq!(update.value(), 1000.0);
        assert_eq!(
            type_in(&mut update, "8000"),
            Some(SliderAction::Changed(8000.0))
        );
    }

    #[test]
    fn a_rate_row_is_taller_while_typing_or_unlimited() {
        let mut s = Slider::rate(DRAW, 240.0);
        let base = s.rate_extra_cells();
        assert_eq!(base, RATE_TICK_CELLS);
        s.input(SliderInput::Activate, &layout());
        assert_eq!(s.rate_extra_cells(), base + RATE_LINE_CELLS);
        s.input(SliderInput::Back, &layout());
        assert_eq!(
            Slider::rate(DRAW, 0.0).rate_extra_cells(),
            base + RATE_LINE_CELLS
        );
        assert_eq!(Slider::new(0.0, 1.0, 0.1, 0.5).rate_extra_cells(), 0);
    }

    #[test]
    fn the_knob_at_either_end_stays_inside_the_rows_box() {
        let theme = Theme::default();
        for scale in [0.8, 1.0, 1.7] {
            let bounds = Rect {
                x: 20.0,
                y: 0.0,
                width: 500.0,
                height: 40.0,
            };
            let l = SliderLayout::new(bounds, &theme, scale);
            let half = theme.widget_knob_width * scale / 2.0;
            // The knob's centre is on the track's ends: its edges are in the row's box,
            // a little in from it.
            assert!(l.track.x - half >= bounds.x + 0.5 * scale, "{scale}");
            assert!(l.track.x + l.track.width + half <= l.hit.x + l.hit.width + 1e-3);
            assert!(l.hit.x + l.hit.width <= l.value.x);
        }
    }
}
