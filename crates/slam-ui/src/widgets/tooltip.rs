//! A help mark and its popup (ADR-0210): a small "?" next to a label. The popup opens when
//! the pointer rests on the mark for the theme's delay, or when the mark is pressed or
//! activated (then it stays until pressed again, Back, or a press elsewhere). It closes
//! when the pointer leaves, unless it was opened by a press.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::{Look, draw};
use crate::anim::{Towards, ease_out_cubic};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::theme::{Theme, faded};

/// What a tooltip understands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TooltipInput {
    PointerMove {
        x: f32,
        y: f32,
    },
    PointerPress {
        x: f32,
        y: f32,
    },
    /// Enter or Space on the focused mark: toggles the popup.
    Activate,
    /// Escape: closes the popup.
    Back,
}

/// Where a tooltip is: the mark and the popup (placed within a screen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipLayout {
    pub mark: Rect,
    pub popup: Rect,
    pub scale: f32,
}

impl TooltipLayout {
    /// Places a mark of the theme's size with its top left at `x`, `y`, and a popup of
    /// `popup_size` (see [`TooltipView::popup_size`]) below it, centred on it; shifted to
    /// stay inside `screen` horizontally and flipped above the mark if it would leave the
    /// bottom.
    pub fn new(
        x: f32,
        y: f32,
        popup_size: [f32; 2],
        screen: &Rect,
        theme: &Theme,
        scale: f32,
    ) -> TooltipLayout {
        let side = theme.tooltip_mark_size * scale;
        let mark = Rect {
            x,
            y,
            width: side,
            height: side,
        };
        let gap = theme.tooltip_gap * scale;
        let [w, h] = popup_size;
        let left = (x + side / 2.0 - w / 2.0)
            .min(screen.x + screen.width - w)
            .max(screen.x);
        let below = y + side + gap;
        let top = if below + h > screen.y + screen.height {
            (y - gap - h).max(screen.y)
        } else {
            below
        };
        TooltipLayout {
            mark,
            popup: Rect {
                x: left,
                y: top,
                width: w,
                height: h,
            },
            scale,
        }
    }
}

/// A tooltip's state on the update thread. Does not allocate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tooltip {
    delay_ns: u64,
    fade_ns: u64,
    open: bool,
    pinned: bool,
    /// The pointer is on the mark (or the open popup) since this time.
    hover_since: Option<u64>,
    /// The popup was closed by hand while the pointer is still over: no reopening until
    /// it leaves.
    dismissed: bool,
    fade: Towards,
}

impl Tooltip {
    pub fn new(theme: &Theme) -> Tooltip {
        Tooltip {
            delay_ns: Theme::ns(theme.tooltip_delay_ms),
            fade_ns: Theme::ns(theme.tooltip_fade_ms),
            open: false,
            pinned: false,
            hover_since: None,
            dismissed: false,
            fade: Towards::default(),
        }
    }

    /// Takes the times of `theme` (the animation setting changed).
    pub fn retime(&mut self, theme: &Theme) {
        self.delay_ns = Theme::ns(theme.tooltip_delay_ms);
        self.fade_ns = Theme::ns(theme.tooltip_fade_ms);
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether a press (or Activate) opened it and it stays.
    pub fn is_pinned(&self) -> bool {
        self.pinned
    }

    /// The popup's opacity at `now_ns`, 0 to 1: fading in and out.
    pub fn fade_at(&self, now_ns: u64) -> f32 {
        let actual = if self.open { 1.0 } else { 0.0 };
        self.fade
            .shown(actual, now_ns, self.fade_ns, ease_out_cubic)
    }

    fn set_open(&mut self, open: bool, now_ns: u64) {
        if self.open == open {
            return;
        }
        let from = self.fade_at(now_ns);
        self.open = open;
        self.fade = Towards::rest(from, now_ns);
        self.fade.aim(
            if open { 1.0 } else { 0.0 },
            now_ns,
            self.fade_ns,
            ease_out_cubic,
        );
        if !open {
            self.pinned = false;
        }
    }

    /// Advances the clock: opens the popup once the pointer has rested for the delay.
    pub fn update(&mut self, now_ns: u64) {
        if !self.open
            && !self.dismissed
            && let Some(since) = self.hover_since
            && now_ns.saturating_sub(since) >= self.delay_ns
        {
            self.set_open(true, now_ns);
        }
    }

    /// Applies `input` at `now_ns`.
    pub fn input(&mut self, input: TooltipInput, layout: &TooltipLayout, now_ns: u64) {
        self.update(now_ns);
        let over = |x: f32, y: f32, open: bool| {
            layout.mark.contains(x, y) || (open && layout.popup.contains(x, y))
        };
        match input {
            TooltipInput::PointerMove { x, y } => {
                if over(x, y, self.open) {
                    self.hover_since.get_or_insert(now_ns);
                } else {
                    self.hover_since = None;
                    self.dismissed = false;
                    if !self.pinned {
                        self.set_open(false, now_ns);
                    }
                }
            }
            TooltipInput::PointerPress { x, y } => {
                if layout.mark.contains(x, y) {
                    if self.open && self.pinned {
                        self.set_open(false, now_ns);
                        self.dismissed = true;
                    } else if self.open {
                        // Opened by hovering: pressing keeps it.
                        self.pinned = true;
                    } else {
                        self.set_open(true, now_ns);
                        self.pinned = true;
                    }
                } else if !over(x, y, self.open) {
                    self.set_open(false, now_ns);
                }
            }
            TooltipInput::Activate => {
                if self.open {
                    self.set_open(false, now_ns);
                    self.dismissed = true;
                } else {
                    self.set_open(true, now_ns);
                    self.pinned = true;
                }
            }
            TooltipInput::Back => {
                if self.open {
                    self.set_open(false, now_ns);
                }
                self.dismissed = true;
            }
        }
    }
}

/// The draw side of a [`Tooltip`]: the mark and the popup's wrapped text, laid out when the
/// scale changes.
pub struct TooltipView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    mark: Line,
    body: Line,
}

impl std::fmt::Debug for TooltipView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TooltipView")
            .field("text", &self.body.text)
            .finish_non_exhaustive()
    }
}

/// The popup's shadow: how far it drops, how soft it is (reference px) and how dark.
const TIP_SHADOW_DROP: f32 = 6.0;
const TIP_SHADOW_BLUR: f32 = 18.0;
const TIP_SHADOW_ALPHA: f32 = 0.5;

/// The most lines a popup wraps to.
const MAX_LINES: u32 = 12;

impl TooltipView {
    /// `text` is the localised help text and `mark` the mark's character (a "?", localised
    /// by the caller). Off the hot paths.
    pub fn new(registry: Arc<FontRegistry>, theme: Theme, mark: &str, text: &str) -> TooltipView {
        let mut view = TooltipView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 1.0,
            mark: Line::new(mark),
            body: Line::new(text),
            theme,
        };
        view.lay_out();
        view
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
    }

    fn lay_out(&mut self) {
        let s = self.scale;
        let mark_face = crate::menu::view::Face {
            size: self.theme.badge_text_size * s,
            weight: self.theme.semibold_weight,
            width: self.theme.caption_width,
        };
        self.type_setter.lay_out_face(&mut self.mark, mark_face);
        let face = self.theme.caption_face(s);
        let width = self.theme.tooltip_max_width * s - 2.0 * self.theme.widget_pad * s;
        self.type_setter
            .lay_out_ellipsis(&mut self.body, face, width.max(0.0), MAX_LINES);
    }

    /// The popup's size at `scale`, for [`TooltipLayout::new`]; lays out again only when
    /// the scale changed.
    pub fn popup_size(&mut self, scale: f32) -> [f32; 2] {
        if scale != self.scale {
            self.scale = scale;
            self.lay_out();
        }
        let pad = self.theme.widget_pad * scale;
        [
            self.body.layout.width() + 2.0 * pad,
            self.body.layout.height() + 2.0 * pad,
        ]
    }

    /// Asks `glyphs` for the glyphs. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.mark
            .layout
            .glyphs()
            .iter()
            .chain(self.body.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    /// Writes the mark, and the popup while it shows, into `shapes` and `text`.
    /// Allocation-free once warm; call [`TooltipView::popup_size`] first at a new scale.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        tooltip: &Tooltip,
        layout: &TooltipLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        self.push_mark(shapes, text, glyphs, tooltip.open, layout, opacity, white);
        let fade = tooltip.fade_at(now_ns);
        if fade > 0.0 {
            self.push_popup(shapes, text, glyphs, layout, opacity * fade, white);
        }
    }

    /// Writes the "?" mark alone, lit when `open`. For a screen that draws the popup in a
    /// layer of its own, over its other texts (see [`TooltipView::push_popup`]).
    #[allow(clippy::too_many_arguments)]
    pub fn push_mark(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        open: bool,
        layout: &TooltipLayout,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let theme = &self.theme;
        let s = layout.scale;
        let fill = if open { theme.bg[4] } else { theme.bg[3] };
        draw(
            shapes,
            white,
            &layout.mark,
            faded(fill, opacity),
            Look::Pill,
            theme,
            s,
        );
        let m = &layout.mark;
        let position = [
            m.x + (m.width - self.mark.layout.width()) / 2.0,
            m.y + (m.height - self.mark.layout.height()) / 2.0,
        ];
        crate::text::push_text(
            text,
            &self.mark.layout,
            position,
            faded(theme.text, opacity),
            glyphs,
            theme,
        );
    }

    /// Writes the popup alone, at `opacity`; [`TooltipView::popup_size`] must have been
    /// called at the layout's scale.
    pub fn push_popup(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        layout: &TooltipLayout,
        opacity: f32,
        white: AtlasRegion,
    ) {
        let theme = &self.theme;
        let s = layout.scale;
        let popup = &layout.popup;
        let shape = Shape {
            radius: theme.panel_radius * s,
            ..Shape::new(
                white.texture,
                white.uv,
                [popup.x, popup.y],
                [popup.width, popup.height],
                // A tier above the cards and the controls on them, so that it stands out.
                faded(theme.bg[4], opacity),
            )
        };
        // The mockup's tip: a shadow of 0 6px 18px at half black, and a 1 px border in the
        // line token.
        if opacity > 0.0 {
            shapes.push_shape(&Shape {
                position: [shape.position[0], shape.position[1] + TIP_SHADOW_DROP * s],
                glow: TIP_SHADOW_BLUR * s,
                shadow: true,
                phase: TIP_SHADOW_DROP * s,
                colour: faded(Color::rgb(0.0, 0.0, 0.0), TIP_SHADOW_ALPHA * opacity),
                ..shape
            });
        }
        shapes.push_shape(&shape);
        shapes.push_shape(&Shape {
            outline: s.max(1.0),
            colour: faded(theme.bg[3], opacity),
            ..shape
        });
        let pad = theme.widget_pad * s;
        crate::text::push_text(
            text,
            &self.body.layout,
            [layout.popup.x + pad, layout.popup.y + pad],
            faded(theme.text, opacity),
            glyphs,
            theme,
        );
    }
}
