//! A segmented control for two to four options (ADR-0210); more options use a dropdown.
//!
//! Keyboard: Left and Right move the selection and stop at the ends (they do not wrap);
//! Activate moves to the next segment and wraps, so a single key reaches every option.

use std::sync::Arc;

use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::focus::push_focus_ring;
use super::{Look, draw};
use crate::anim::{Towards, ease_out_cubic};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Theme, faded};

/// The most segments.
pub const MAX_SEGMENTS: usize = 4;

/// What a segmented control understands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SegmentedInput {
    /// Left arrow: the previous segment; stays at the first.
    Left,
    /// Right arrow: the next segment; stays at the last.
    Right,
    /// Enter, Space: the next segment, wrapping to the first.
    Activate,
    /// Primary button pressed at `x`, `y`: selects the segment under it.
    PointerPress { x: f32, y: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentedAction {
    /// The selection changed to this segment.
    Changed(usize),
}

/// Where a segmented control is: equal segments side by side filling `bounds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentedLayout {
    pub bounds: Rect,
    pub count: usize,
    pub inset: f32,
    pub scale: f32,
}

impl SegmentedLayout {
    pub fn new(bounds: Rect, count: usize, theme: &Theme, scale: f32) -> SegmentedLayout {
        SegmentedLayout {
            bounds,
            count: count.clamp(1, MAX_SEGMENTS),
            inset: theme.segmented_inset * scale,
            scale,
        }
    }

    fn segment_width(&self) -> f32 {
        (self.bounds.width - 2.0 * self.inset).max(0.0) / self.count as f32
    }

    /// Segment `index`'s rectangle, inside the track's inset.
    pub fn segment(&self, index: usize) -> Rect {
        let width = self.segment_width();
        Rect {
            x: self.bounds.x + self.inset + width * index as f32,
            y: self.bounds.y + self.inset,
            width,
            height: (self.bounds.height - 2.0 * self.inset).max(0.0),
        }
    }

    /// The segment under `x`, `y`.
    pub fn segment_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.bounds.contains(x, y) {
            return None;
        }
        let width = self.segment_width();
        if width <= 0.0 {
            return None;
        }
        let index = ((x - self.bounds.x - self.inset) / width).floor();
        Some((index.max(0.0) as usize).min(self.count - 1))
    }
}

/// A segmented control's state on the update thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segmented {
    count: usize,
    selected: usize,
    focused: bool,
    plate: Towards,
    /// The row has no name above the control (a card whose title says it).
    bare: bool,
    /// How many of the segments, from the first, can be chosen; the others are dim.
    available: usize,
}

impl Segmented {
    /// `count` segments (clamped to `2..=4`) with `selected` chosen (clamped).
    pub fn new(count: usize, selected: usize) -> Segmented {
        let count = count.clamp(2, MAX_SEGMENTS);
        let selected = selected.min(count - 1);
        Segmented {
            count,
            selected,
            focused: false,
            plate: Towards::rest(selected as f32, 0),
            bare: false,
            available: count,
        }
    }

    /// Lets only the first `available` segments be chosen.
    pub fn set_available(&mut self, available: usize) {
        self.available = available.clamp(1, self.count);
    }

    pub fn available(&self) -> usize {
        self.available
    }

    /// A control without a name above it.
    pub fn bare(mut self) -> Segmented {
        self.bare = true;
        self
    }

    pub fn is_bare(&self) -> bool {
        self.bare
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Sets the selection without reporting an action or animating.
    pub fn set(&mut self, selected: usize) {
        self.selected = selected.min(self.count - 1);
    }

    /// Sets the selection and slides the plate to it.
    pub fn set_at(&mut self, selected: usize, now_ns: u64, slide_ns: u64) {
        let from = self.plate_at(now_ns, slide_ns);
        self.set(selected);
        self.plate = Towards::rest(from, now_ns);
        self.plate
            .aim(self.selected as f32, now_ns, slide_ns, ease_out_cubic);
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Whether the control has keyboard focus (draws the focus ring).
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Where the selected plate is, in segments, at `now_ns`.
    pub fn plate_at(&self, now_ns: u64, slide_ns: u64) -> f32 {
        self.plate
            .shown(self.selected as f32, now_ns, slide_ns, ease_out_cubic)
    }

    fn select(&mut self, index: usize) -> Option<SegmentedAction> {
        let index = index.min(self.count - 1);
        if index == self.selected || index >= self.available {
            return None;
        }
        self.selected = index;
        Some(SegmentedAction::Changed(index))
    }

    /// Applies `input` without animating. Does not allocate.
    pub fn input(
        &mut self,
        input: SegmentedInput,
        layout: &SegmentedLayout,
    ) -> Option<SegmentedAction> {
        match input {
            SegmentedInput::Left => self.select(self.selected.saturating_sub(1)),
            SegmentedInput::Right => self.select(self.selected + 1),
            SegmentedInput::Activate => self.select((self.selected + 1) % self.count),
            SegmentedInput::PointerPress { x, y } => {
                let index = layout.segment_at(x, y)?;
                self.select(index)
            }
        }
    }

    /// [`Segmented::input`] that slides the plate over `slide_ns` from where it is at
    /// `now_ns`.
    pub fn input_at(
        &mut self,
        input: SegmentedInput,
        layout: &SegmentedLayout,
        now_ns: u64,
        slide_ns: u64,
    ) -> Option<SegmentedAction> {
        let from = self.plate_at(now_ns, slide_ns);
        let action = self.input(input, layout);
        if action.is_some() {
            self.plate = Towards::rest(from, now_ns);
            self.plate
                .aim(self.selected as f32, now_ns, slide_ns, ease_out_cubic);
        }
        action
    }
}

/// The draw side of [`Segmented`].
pub struct SegmentedView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    width: f32,
    labels: Vec<Line>,
    bare: bool,
    /// A label did not fit even shrunk and got an ellipsis.
    cut: bool,
}

impl SegmentedView {
    pub(crate) fn option_line(&self, index: usize) -> Option<&Line> {
        self.labels.get(index)
    }
}

impl std::fmt::Debug for SegmentedView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SegmentedView")
            .field("labels", &self.labels.len())
            .finish_non_exhaustive()
    }
}

/// How lit (0 to 1) the label of segment `index` is while the plate is at `at`, in segments: it
/// is full over the label and gives way to its neighbour's as the plate moves.
pub(crate) fn label_lit(at: f32, index: usize) -> f32 {
    (1.0 - (at - index as f32).abs()).clamp(0.0, 1.0)
}

impl SegmentedView {
    /// `labels` are the localised segment labels (at most [`MAX_SEGMENTS`] are used). Lays
    /// them out once: call it off the hot paths.
    pub fn new<S: AsRef<str>>(
        registry: Arc<FontRegistry>,
        theme: Theme,
        labels: &[S],
    ) -> SegmentedView {
        let mut view = SegmentedView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 1.0,
            width: f32::INFINITY,
            labels: labels
                .iter()
                .take(MAX_SEGMENTS)
                .map(|l| Line::new(l.as_ref()))
                .collect(),
            theme,
            bare: false,
            cut: false,
        };
        view.lay_out();
        view
    }

    /// A view of a control without a name above it.
    pub fn bare(mut self) -> SegmentedView {
        self.bare = true;
        self
    }

    pub fn is_bare(&self) -> bool {
        self.bare
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
    }

    fn lay_out(&mut self) {
        let face = self.theme.value_face(self.scale);
        self.cut = false;
        for label in &mut self.labels {
            // A label that does not fit shrinks to 85 % of its size before it is cut.
            let mut fitted = false;
            for shrink in crate::theme::typography::FIT_STEPS {
                let smaller = crate::menu::view::Face {
                    size: face.size * shrink,
                    ..face
                };
                self.type_setter.lay_out_face(label, smaller);
                if label.layout.width() <= self.width {
                    fitted = true;
                    break;
                }
            }
            if !fitted {
                self.cut = true;
                let smallest = crate::menu::view::Face {
                    size: face.size * crate::theme::typography::MIN_FIT,
                    ..face
                };
                self.type_setter
                    .lay_out_ellipsis(label, smallest, self.width, 1);
            }
        }
    }

    /// Asks `glyphs` for every glyph of every label. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.labels
            .iter()
            .flat_map(|line| line.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    /// Lays the labels out for `layout` if that changed. Returns whether every label shows
    /// whole (shrunk at most), not cut by an ellipsis.
    pub fn fit(&mut self, layout: &SegmentedLayout) -> bool {
        // The label is centred in a segment without icons, so one pad is enough in total.
        let width = (layout.segment(0).width - self.theme.widget_pad * layout.scale).max(0.0);
        if layout.scale != self.scale || width != self.width {
            self.scale = layout.scale;
            self.width = width;
            self.lay_out();
        }
        !self.cut
    }

    /// Writes the control into `shapes` and its labels into `text`. Allocation-free once
    /// warm and once the batches have room.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        state: &Segmented,
        layout: &SegmentedLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        self.fit(layout);
        let theme = &self.theme;
        let s = layout.scale;
        draw(
            shapes,
            white,
            &layout.bounds,
            faded(theme.bg[0], opacity),
            Look::Round,
            theme,
            s,
        );
        let slide = Theme::ns(theme.control_slide_ms);
        let at = state.plate_at(now_ns, slide);
        let first = layout.segment(0);
        let plate = Rect {
            x: first.x + first.width * at,
            ..first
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
        if state.focused {
            push_focus_ring(shapes, white, &layout.bounds, theme, s, opacity);
        }
        for (i, line) in self.labels.iter().enumerate().take(layout.count) {
            let rect = layout.segment(i);
            // The colours cross-fade as the plate passes: each label is lit by how much of the
            // plate is over it.
            let lit = label_lit(at, i);
            let colour = theme.disabled_text.mix(theme.text, lit);
            // One that cannot be chosen is dimmer than those that wait to be.
            let opacity = if i < state.available {
                opacity
            } else {
                0.5 * opacity
            };
            let position = [
                rect.x + (rect.width - line.layout.width()) / 2.0,
                rect.y + (rect.height - line.layout.height()) / 2.0,
            ];
            crate::text::push_text(
                text,
                &line.layout,
                position,
                faded(colour, opacity),
                glyphs,
                theme,
            );
        }
    }
}
