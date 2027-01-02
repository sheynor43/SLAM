//! Buttons of the slam style (ADR-0210): primary, normal, danger, link and icon, each idle,
//! hovered (lighter), pressed (darker and a little smaller), disabled or focused (the
//! keyboard ring). A danger button can ask for a hold to confirm.

use std::sync::Arc;

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::ShapeBatch;
use slam_render::sprite::SpriteBatch;
use slam_text::{FontRegistry, Glyph, GlyphCache, GlyphKey};

use super::focus::push_focus_ring;
use super::hold::{HoldAction, HoldConfirm, HoldInput, HoldLayout, HoldShape, HoldView};
use super::{Look, draw};
use crate::anim::{Towards, ease_out_cubic};
use crate::menu::Rect;
use crate::menu::view::{Line, Typesetter};
use crate::settings_screen::icons::{Icon, push_icon};
use crate::theme::{Theme, faded};

/// What a button looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    /// The scheme's solid colour with dark text: the screen's main action.
    Primary,
    /// A plate in a background step, with an optional icon.
    Normal,
    /// Tinted by the error colour; with [`Button::with_hold`] it fills while held.
    Danger,
    /// Text with an icon and no plate: opens something outside the game.
    Link,
    /// A square plate with an icon alone.
    Icon,
}

/// An icon on a button or tile: one of the MSDF set, or a character drawn as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonIcon {
    Msdf(Icon),
    Char(char),
}

/// What a button understands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ButtonInput {
    PointerMove {
        x: f32,
        y: f32,
    },
    PointerPress {
        x: f32,
        y: f32,
    },
    PointerRelease {
        x: f32,
        y: f32,
    },
    /// Enter or Space went down.
    Activate,
    /// Enter or Space went up (matters to a hold).
    ActivateRelease,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    /// Pressed and released inside, or activated by the keyboard.
    Pressed,
    /// A hold button was held to the end.
    Confirmed,
}

/// Where a button is: `bounds` is both the hit area and the plate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonLayout {
    pub bounds: Rect,
    pub scale: f32,
}

impl ButtonLayout {
    pub fn new(bounds: Rect, scale: f32) -> ButtonLayout {
        ButtonLayout { bounds, scale }
    }

    /// A button of the theme's height at `x`, `y`. `width` is the content's width (see
    /// [`ButtonView::content_width`]) plus padding, the plate's height for an icon button,
    /// or `available` for a full-width one.
    pub fn sized(
        button: &Button,
        x: f32,
        y: f32,
        content_width: f32,
        available: f32,
        theme: &Theme,
        scale: f32,
    ) -> ButtonLayout {
        let height = theme.widget_height * scale;
        let width = if button.full_width {
            available
        } else if button.kind == ButtonKind::Icon {
            height
        } else if button.kind == ButtonKind::Link {
            content_width
        } else {
            content_width + 2.0 * theme.widget_pad * scale
        };
        ButtonLayout {
            bounds: Rect {
                x,
                y,
                width,
                height,
            },
            scale,
        }
    }
}

/// A button's state on the update thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Button {
    kind: ButtonKind,
    full_width: bool,
    enabled: bool,
    focused: bool,
    hovered: bool,
    pressed: bool,
    hold: Option<HoldConfirm>,
}

impl Button {
    pub fn new(kind: ButtonKind) -> Button {
        Button {
            kind,
            full_width: false,
            enabled: true,
            focused: false,
            hovered: false,
            pressed: false,
            hold: None,
        }
    }

    /// The reset-to-default button (ADR-0210): an icon button that confirms by a hold. Pair
    /// it with [`ButtonView::reset`].
    pub fn reset(theme: &Theme) -> Button {
        Button::new(ButtonKind::Icon).with_hold(theme)
    }

    /// Spans the whole width it is given.
    pub fn full_width(mut self) -> Button {
        self.full_width = true;
        self
    }

    /// Asks the user to hold the button for the theme's time instead of clicking it; the
    /// action is [`ButtonAction::Confirmed`].
    pub fn with_hold(mut self, theme: &Theme) -> Button {
        self.hold = Some(HoldConfirm::new(theme));
        self
    }

    pub fn kind(&self) -> ButtonKind {
        self.kind
    }

    pub fn is_full_width(&self) -> bool {
        self.full_width
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    /// Whether the pointer is down on the button and still over it.
    pub fn is_pressed(&self) -> bool {
        self.pressed && self.hovered
    }

    pub fn hold(&self) -> Option<&HoldConfirm> {
        self.hold.as_ref()
    }

    /// A disabled button ignores input and shows no hover, press or hold.
    pub fn set_enabled(&mut self, enabled: bool, now_ns: u64) {
        self.enabled = enabled;
        if !enabled {
            self.hovered = false;
            self.pressed = false;
            if let Some(hold) = &mut self.hold {
                hold.cancel(now_ns);
            }
        }
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Takes the hold's times from `theme` (the animation setting changed).
    pub fn retime(&mut self, theme: &Theme) {
        if let Some(hold) = &mut self.hold {
            hold.retime(theme);
        }
    }

    /// Advances a hold's clock; call it every update tick while a hold may be running.
    pub fn update(&mut self, now_ns: u64) -> Option<ButtonAction> {
        self.hold
            .as_mut()?
            .update(now_ns)
            .map(|HoldAction::Confirmed| ButtonAction::Confirmed)
    }

    /// Applies `input` at `now_ns`. Does not allocate.
    pub fn input(
        &mut self,
        input: ButtonInput,
        layout: &ButtonLayout,
        now_ns: u64,
    ) -> Option<ButtonAction> {
        if !self.enabled {
            return None;
        }
        let hold_layout = HoldLayout {
            bounds: layout.bounds,
            scale: layout.scale,
        };
        let confirmed = |hold: &mut HoldConfirm, input: HoldInput| {
            hold.input(input, &hold_layout, now_ns)
                .map(|HoldAction::Confirmed| ButtonAction::Confirmed)
        };
        match input {
            ButtonInput::PointerMove { x, y } => {
                self.hovered = layout.bounds.contains(x, y);
                self.hold
                    .as_mut()
                    .and_then(|h| confirmed(h, HoldInput::PointerMove { x, y }))
            }
            ButtonInput::PointerPress { x, y } => {
                if !layout.bounds.contains(x, y) {
                    return None;
                }
                self.hovered = true;
                self.pressed = true;
                self.hold
                    .as_mut()
                    .and_then(|h| confirmed(h, HoldInput::PointerPress { x, y }))
            }
            ButtonInput::PointerRelease { x, y } => {
                let was = std::mem::take(&mut self.pressed);
                self.hovered = layout.bounds.contains(x, y);
                match &mut self.hold {
                    Some(hold) => confirmed(hold, HoldInput::PointerRelease),
                    None if was && self.hovered => Some(ButtonAction::Pressed),
                    None => None,
                }
            }
            ButtonInput::Activate => match &mut self.hold {
                Some(hold) => confirmed(hold, HoldInput::KeyDown),
                None => Some(ButtonAction::Pressed),
            },
            ButtonInput::ActivateRelease => self
                .hold
                .as_mut()
                .and_then(|h| confirmed(h, HoldInput::KeyUp)),
        }
    }
}

/// A link tile (ADR-0210): an icon, a title and a hint on a plate, one link. Laid out in a
/// grid by the caller; it behaves as a normal [`Button`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkTile {
    pub button: Button,
}

impl Default for LinkTile {
    fn default() -> Self {
        LinkTile::new()
    }
}

impl LinkTile {
    pub fn new() -> LinkTile {
        LinkTile {
            button: Button::new(ButtonKind::Normal),
        }
    }

    /// A tile of the theme's tile height filling `width` at `x`, `y`.
    pub fn layout(x: f32, y: f32, width: f32, theme: &Theme, scale: f32) -> ButtonLayout {
        ButtonLayout::new(
            Rect {
                x,
                y,
                width,
                height: theme.link_tile_height * scale,
            },
            scale,
        )
    }

    pub fn input(
        &mut self,
        input: ButtonInput,
        layout: &ButtonLayout,
        now_ns: u64,
    ) -> Option<ButtonAction> {
        self.button.input(input, layout, now_ns)
    }
}

/// The colours of a button's plate and text in its state.
fn colours(
    theme: &Theme,
    kind: ButtonKind,
    enabled: bool,
    hovered: bool,
    pressed: bool,
) -> (Color, Color) {
    let step = |idle: Color, hover: Color, press: Color| {
        if pressed {
            press
        } else if hovered {
            hover
        } else {
            idle
        }
    };
    if !enabled {
        let text = theme.disabled_text;
        return match kind {
            ButtonKind::Link => (
                Color {
                    a: 0.0,
                    ..theme.bg[2]
                },
                text,
            ),
            _ => (theme.bg[2], text),
        };
    }
    match kind {
        ButtonKind::Primary => (
            step(
                theme.primary,
                theme.primary_light,
                Color::mix(theme.primary, theme.bg[0], 0.25),
            ),
            theme.bg[0],
        ),
        ButtonKind::Normal | ButtonKind::Icon => {
            (step(theme.bg[2], theme.bg[3], theme.bg[1]), theme.text)
        }
        ButtonKind::Danger => (
            step(
                Color::mix(theme.bg[2], theme.error, 0.3),
                Color::mix(theme.bg[2], theme.error, 0.42),
                Color::mix(theme.bg[2], theme.error, 0.2),
            ),
            Color::mix(theme.error, Color::WHITE, 0.3),
        ),
        ButtonKind::Link => (
            Color {
                a: 0.0,
                ..theme.bg[2]
            },
            step(theme.primary_light, theme.text, theme.primary),
        ),
    }
}

/// A tile's plate and title colours in its state.
pub(super) fn colours_of_tile(theme: &Theme, button: &Button) -> (Color, Color) {
    colours(
        theme,
        ButtonKind::Normal,
        button.enabled,
        button.hovered,
        button.is_pressed(),
    )
}

/// The draw side of a [`Button`]: its label and icon.
pub struct ButtonView {
    theme: Theme,
    type_setter: Typesetter,
    scale: f32,
    width: f32,
    label: Line,
    icon: Option<ButtonIcon>,
    glyph: Line,
    hold: HoldView,
    ring: HoldView,
    /// A big button: its content from the left edge, a larger text, and a mark at the right.
    left: bool,
    /// The arrow-out-of-a-box icon at the right: the button opens something outside the game.
    external: bool,
    /// How far the hover has come, 0 to 1: the fill fades between its idle and hovered colours.
    hover: Towards,
    /// A label that is cut from its start (a path); set by [`ButtonView::with_tail_cut`].
    tail: Option<TailCut>,
    wrap: bool,
    /// The label did not fit even shrunk and got an ellipsis.
    cut: bool,
    /// The icon turns: when it started, and when the turn it is in ends once the work is over.
    turn_from: Option<u64>,
    turn_until: Option<u64>,
    /// The label was replaced: it comes in from when it is next drawn.
    label_new: bool,
    label_since: Option<u64>,
}

/// The state of a label cut from its start.
struct TailCut {
    /// The whole text, of which `label` shows the end.
    source: String,
    /// Bytes of `source` kept at most; the end of a longer one is shown.
    capacity: usize,
    ellipsis: Line,
}

const ELLIPSIS: char = '\u{2026}';

/// How small a label shrinks to fit its button before it gets an ellipsis.
const SHRINK_MIN: f32 = crate::theme::typography::MIN_FIT;

/// The hold ring's size over the bare icon it goes round.
const RING_OVER_ICON: f32 = 1.45;

impl std::fmt::Debug for ButtonView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ButtonView")
            .field("label", &self.label.text)
            .finish_non_exhaustive()
    }
}

impl ButtonView {
    /// `label` is localised (empty for an icon button). Lays the texts out once: call it
    /// off the hot paths.
    pub fn new(
        registry: Arc<FontRegistry>,
        theme: Theme,
        label: &str,
        icon: Option<ButtonIcon>,
    ) -> ButtonView {
        let glyph = match icon {
            Some(ButtonIcon::Char(c)) => Line::new(&c.to_string()),
            _ => Line::new(""),
        };
        let mut view = ButtonView {
            type_setter: Typesetter::new(registry, theme.font_weight),
            scale: 1.0,
            width: f32::INFINITY,
            label: Line::new(label),
            icon,
            glyph,
            hold: HoldView::new(theme, HoldShape::Bar),
            ring: HoldView::new(theme, HoldShape::Ring),
            left: false,
            external: false,
            hover: Towards::rest(0.0, 0),
            tail: None,
            wrap: false,
            cut: false,
            turn_from: None,
            turn_until: None,
            label_new: false,
            label_since: None,
            theme,
        };
        view.lay_out();
        view
    }

    /// A big button (ADR-0210): the icon and the text from the left edge, in the size of
    /// widget texts, and, if `external`, the arrow-out-of-a-box icon at the right (for what
    /// opens outside the game).
    pub fn centred(mut self, external: bool) -> ButtonView {
        self.left = false;
        self.external = external;
        self
    }

    /// Keep the full label in a compact button, wrapping it when needed.
    pub fn with_wrap(mut self) -> Self {
        self.wrap = true;
        self
    }

    pub fn label_height(&self) -> f32 {
        self.label.layout.height()
    }

    pub fn left_aligned(mut self, external: bool) -> ButtonView {
        self.left = true;
        self.external = external;
        self.lay_out();
        self
    }

    /// Makes the label one that is cut from its start with an ellipsis when it does not
    /// fit (the end of a path matters most), and reserves room for `capacity` bytes of it
    /// so that [`ButtonView::set_label`] does not allocate. Call it off the hot paths.
    pub fn with_tail_cut(mut self, capacity: usize) -> ButtonView {
        let mut source = String::with_capacity(capacity + ELLIPSIS.len_utf8());
        source.push_str(&self.label.text);
        self.label
            .text
            .reserve((capacity + ELLIPSIS.len_utf8()).saturating_sub(self.label.text.len()));
        self.tail = Some(TailCut {
            source,
            capacity,
            ellipsis: Line::new(&ELLIPSIS.to_string()),
        });
        self.lay_out();
        self
    }

    /// Shows `text` as the label (the text of a status that changes); lays it out again.
    pub fn set_label(&mut self, text: &str) {
        if let Some(tail) = &mut self.tail {
            if tail.source == text {
                return;
            }
            tail.source.clear();
            let mut start = text.len().saturating_sub(tail.capacity);
            while !text.is_char_boundary(start) {
                start += 1;
            }
            if start > 0 {
                tail.source.push(ELLIPSIS);
            }
            tail.source.push_str(&text[start..]);
            self.lay_out();
            return;
        }
        if self.label.text != text {
            // A number counting on in the same text (a download) is not a new text.
            let words = |s: &str| s.chars().filter(|c| !c.is_ascii_digit()).count();
            let same = words(&self.label.text) == words(text)
                && self
                    .label
                    .text
                    .chars()
                    .filter(|c| !c.is_ascii_digit())
                    .eq(text.chars().filter(|c| !c.is_ascii_digit()));
            self.label_new |= !same && !self.label.text.is_empty();
            self.label.text.clear();
            self.label.text.push_str(text);
            self.lay_out();
        }
    }

    /// Goes on with the motion of the view this one takes the place of.
    pub(crate) fn carry_motion(&mut self, old: &ButtonView) {
        self.hover = old.hover;
        self.turn_from = old.turn_from;
        self.turn_until = old.turn_until;
        self.label_new = old.label_new;
        self.label_since = old.label_since;
    }

    /// What the button started is under way: its icon turns until it is over and then to the
    /// end of the turn. Each turn starts and ends gently.
    pub fn set_busy(&mut self, busy: bool, now_ns: u64) {
        let turn = Theme::ns(self.theme.busy_turn_ms);
        if busy {
            if self.turn_from.is_none() {
                self.turn_from = Some(now_ns);
            }
            self.turn_until = None;
        } else if let Some(from) = self.turn_from {
            let until = *self.turn_until.get_or_insert_with(|| {
                from + (now_ns.saturating_sub(from) / turn + 1).saturating_mul(turn)
            });
            if now_ns >= until {
                self.turn_from = None;
                self.turn_until = None;
            }
        }
    }

    /// The angle of the icon at `now_ns`, radians: against the clock, as the reset arrow
    /// points.
    fn icon_angle(&self, now_ns: u64) -> f32 {
        let Some(from) = self.turn_from else {
            return 0.0;
        };
        if self.theme.animations == crate::theme::Animations::Off {
            return 0.0;
        }
        let turn = Theme::ns(self.theme.busy_turn_ms);
        let t = (now_ns.saturating_sub(from) % turn) as f32 / turn as f32;
        -std::f32::consts::TAU * crate::anim::ease_in_out_cubic(t)
    }

    /// The face of the label and the mark.
    fn face(&self) -> crate::menu::view::Face {
        self.theme
            .semibold_face(self.theme.button_text_size * self.scale)
    }

    /// The view of [`Button::reset`]: the reset icon, drawn with a ring while held.
    pub fn reset(registry: Arc<FontRegistry>, theme: Theme) -> ButtonView {
        ButtonView::new(registry, theme, "", Some(ButtonIcon::Msdf(Icon::Reset)))
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        self.theme = *theme;
        self.hold.set_theme(theme);
        self.ring.set_theme(theme);
    }

    fn lay_out(&mut self) {
        let face = self.face();
        if self.tail.is_some() {
            self.lay_out_tail(face);
        } else if self.wrap {
            self.type_setter
                .lay_out_wrapped(&mut self.label, face, self.width);
        } else {
            // A label too long for the button first shrinks, down to SHRINK_MIN of its size,
            // and only then is cut with an ellipsis.
            let mut face = face;
            self.cut = false;
            if self.width.is_finite() && !self.label.text.is_empty() {
                self.type_setter.lay_out_face(&mut self.label, face);
                let natural = self.label.layout.width();
                if natural > self.width && natural > 0.0 {
                    let k = (self.width / natural).clamp(SHRINK_MIN, 1.0);
                    face.size *= k;
                    self.cut = natural * k > self.width + 0.5;
                }
            }
            self.type_setter
                .lay_out_ellipsis(&mut self.label, face, self.width, 1);
        }
        if matches!(self.icon, Some(ButtonIcon::Char(_))) {
            self.type_setter.lay_out_face(&mut self.glyph, face);
        }
    }

    /// Lays the label out as the end of the tail cut's source that fits, with an ellipsis
    /// before it when the head is dropped.
    fn lay_out_tail(&mut self, face: crate::menu::view::Face) {
        let Some(tail) = &mut self.tail else {
            return;
        };
        self.label.text.clear();
        self.label.text.push_str(&tail.source);
        self.type_setter.lay_out_face(&mut self.label, face);
        let total = self.label.layout.width();
        if total <= self.width {
            return;
        }
        self.type_setter.lay_out_face(&mut tail.ellipsis, face);
        // Drop the head until the rest and an ellipsis fit.
        let need = total - (self.width - tail.ellipsis.layout.width());
        let mut cut = self
            .label
            .layout
            .glyphs()
            .iter()
            .find(|g| g.x >= need)
            .map_or(self.label.text.len(), |g| g.cluster as usize)
            .min(self.label.text.len());
        while !self.label.text.is_char_boundary(cut) {
            cut += 1;
        }
        self.label.text.replace_range(..cut, "");
        self.label.text.insert(0, ELLIPSIS);
        self.type_setter.lay_out_face(&mut self.label, face);
    }

    /// The side of the external icon's box: its drawing fills three quarters of it.
    fn mark_side(&self) -> f32 {
        if self.external {
            self.face().size * 1.25
        } else {
            0.0
        }
    }

    fn icon_side(&self) -> f32 {
        match self.icon {
            Some(ButtonIcon::Char(_)) => self.glyph.layout.width(),
            Some(ButtonIcon::Msdf(_)) if self.left => {
                self.theme.button_text_size * self.scale * 1.3
            }
            Some(ButtonIcon::Msdf(_)) => self.theme.caption_size * self.scale * 1.3,
            None => 0.0,
        }
    }

    fn gap(&self) -> f32 {
        if self.icon.is_some() && !self.label.text.is_empty() {
            self.padding() * 0.5
        } else {
            0.0
        }
    }

    fn padding(&self) -> f32 {
        // A centred label that wraps gets more of a narrow button; one from the left edge
        // stands where the other big buttons' do.
        let share = if self.wrap && !self.left { 0.5 } else { 1.0 };
        self.theme.widget_pad * self.scale * share
    }

    /// The width of the icon, the gap and the text at the scale last drawn (or 1): what a
    /// button of this content needs without its padding.
    pub fn content_width(&self) -> f32 {
        // A centred button's external mark follows its text.
        let mark = if self.external && !self.left {
            self.mark_side() * 0.9 + self.theme.widget_pad * 0.5 * self.scale
        } else {
            0.0
        };
        self.icon_side() + self.gap() + self.label.layout.width() + mark
    }

    /// Asks `glyphs` for every glyph the button shows. Returns how many are not ready yet.
    pub fn request_glyphs(&self, glyphs: &mut GlyphCache) -> usize {
        self.label
            .layout
            .glyphs()
            .iter()
            .chain(self.glyph.layout.glyphs())
            .filter(|g| matches!(glyphs.glyph(GlyphKey::of(g)), Glyph::Pending))
            .count()
    }

    /// Lays the label out for `layout` if that changed. Returns whether the label shows
    /// whole (shrunk at most), not cut by an ellipsis.
    /// The label as [`ButtonView::fit`] last laid it out: the stable interface's settings
    /// panel draws it on a button of its own look (ADR-0320).
    pub(crate) fn label_line(&self) -> &Line {
        &self.label
    }

    pub fn fit(&mut self, layout: &ButtonLayout) -> bool {
        let changed_scale = layout.scale != self.scale;
        self.scale = layout.scale;
        let pad = self.padding();
        let width = if self.label.text.is_empty() {
            0.0
        } else {
            let mark = if self.external {
                self.mark_side() + pad
            } else {
                0.0
            };
            (layout.bounds.width - 2.0 * pad - self.icon_side() - self.gap() - mark).max(0.0)
        };
        if changed_scale || width != self.width {
            self.width = width;
            self.lay_out();
        }
        !self.cut
    }

    /// Writes the button into `shapes` and its content into `text`. Allocation-free once
    /// warm and once the batches have room.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        shapes: &mut ShapeBatch,
        text: &mut SpriteBatch,
        glyphs: &mut GlyphCache,
        button: &Button,
        layout: &ButtonLayout,
        opacity: f32,
        white: AtlasRegion,
        now_ns: u64,
    ) {
        self.fit(layout);
        let pad = self.padding();
        let icon_only = self.label.text.is_empty();
        let theme = &self.theme;
        let s = layout.scale;
        let pressed = button.is_pressed();
        let fade = Theme::ns(theme.control_slide_ms / 2.0);
        self.hover.aim(
            f32::from(u8::from(button.hovered)),
            now_ns,
            fade,
            ease_out_cubic,
        );
        let hover = self.hover.at(now_ns, fade, ease_out_cubic);
        let (idle, _) = colours(theme, button.kind, button.enabled, false, pressed);
        let (hot, ink) = colours(theme, button.kind, button.enabled, true, pressed);
        let mut fill = if button.hovered || hover > 0.0 {
            Color::mix(idle, hot, hover)
        } else {
            idle
        };
        // The reset button is a bare icon (ADR-0210): no plate, dim at rest, bright when
        // pointed at or focused.
        let bare = button.kind == ButtonKind::Icon;
        let mut ink = ink;
        if bare {
            fill = Color { a: 0.0, ..fill };
            if button.enabled {
                let lit = if button.focused { 1.0 } else { hover };
                ink = Color::mix(theme.disabled_text, theme.text, lit);
            }
        }
        let shrink = if pressed {
            theme.control_press_scale
        } else {
            1.0
        };
        let plate = Rect {
            x: layout.bounds.x + layout.bounds.width * (1.0 - shrink) / 2.0,
            y: layout.bounds.y + layout.bounds.height * (1.0 - shrink) / 2.0,
            width: layout.bounds.width * shrink,
            height: layout.bounds.height * shrink,
        };
        if fill.a > 0.0 {
            draw(
                shapes,
                white,
                &plate,
                faded(fill, opacity),
                Look::Round,
                theme,
                s,
            );
        }
        if let Some(hold) = &button.hold {
            if bare {
                // A ring round the icon, in the controls' accent, filling while held.
                let side = (self.icon_side() * RING_OVER_ICON).min(plate.width.min(plate.height));
                let ring = Rect {
                    x: plate.x + (plate.width - side) / 2.0,
                    y: plate.y + (plate.height - side) / 2.0,
                    width: side,
                    height: side,
                };
                self.ring.push(
                    shapes,
                    hold,
                    &ring,
                    theme.control_accent,
                    opacity,
                    now_ns,
                    white,
                    s,
                );
            } else {
                self.hold.push(
                    shapes,
                    hold,
                    &plate,
                    Color {
                        a: 0.55,
                        ..theme.error
                    },
                    opacity,
                    now_ns,
                    white,
                    s,
                );
            }
        }
        if button.focused && !bare {
            push_focus_ring(shapes, white, &layout.bounds, theme, s, opacity);
        }
        // The text and marks shrink with the plate. Fitting the text against the
        // unpressed bounds is then valid throughout the hold.
        let first = text.len();
        let plate = layout.bounds;
        let ink = faded(ink, opacity);
        let (icon_side, gap) = (self.icon_side(), self.gap());
        // A centred button's icon and text are one group, centred by what is drawn: the
        // icon's ink (its drawing has margins in its box), the text's width and the mark.
        let (ink_width, ink_inset) = match self.icon {
            Some(ButtonIcon::Msdf(icon)) if !self.left => {
                let [left, width] = super::icon_ink(icon);
                (width / 24.0 * icon_side, left / 24.0 * icon_side)
            }
            _ => (icon_side, 0.0),
        };
        let mark = if self.external && !self.left {
            self.mark_side() * 0.9 + self.theme.widget_pad * 0.5 * s
        } else {
            0.0
        };
        let group = ink_width + gap + self.label.layout.width() + mark;
        let mut x = if self.left {
            plate.x + pad
        } else {
            plate.x + (plate.width - group).max(0.0) / 2.0
        };
        x -= ink_inset;
        match self.icon {
            Some(ButtonIcon::Msdf(icon)) => {
                let rect = Rect {
                    x,
                    y: plate.y,
                    width: icon_side,
                    height: plate.height,
                };
                let from = text.len();
                push_icon(text, glyphs, &rect, 1.0, ink, icon, theme);
                let angle = self.icon_angle(now_ns);
                if angle != 0.0 {
                    let map =
                        slam_render::sprite::Affine::about(rect.centre(), 1.0, angle, [0.0; 2]);
                    text.transform_from(from, &map, [1.0; 4]);
                }
            }
            Some(ButtonIcon::Char(_)) => {
                let position = [
                    x,
                    plate.y + (plate.height - self.glyph.layout.height()) / 2.0,
                ];
                crate::text::push_text(text, &self.glyph.layout, position, ink, glyphs, theme);
            }
            None => {}
        }
        x += ink_inset + ink_width + gap;
        if !icon_only {
            let y = if self.label.layout.lines().len() > 1 {
                plate.y + (plate.height - self.label.layout.height()) / 2.0
            } else {
                super::optical_top(&self.label.layout, plate.y + plate.height / 2.0)
            };
            // A new text rises into the old one's place as it fades in.
            if std::mem::take(&mut self.label_new) {
                self.label_since = Some(now_ns);
            }
            let theme = &self.theme;
            let t = self.label_since.map_or(1.0, |since| {
                crate::anim::ease_in_out_cubic(crate::anim::progress(
                    since,
                    now_ns,
                    Theme::ns(theme.status_change_ms),
                ))
            });
            if t >= 1.0 {
                self.label_since = None;
            }
            let rise = if theme.animations == crate::theme::Animations::Full {
                (1.0 - t) * 0.4 * self.label.layout.height()
            } else {
                0.0
            };
            let position = [x, y + rise];
            let ink = faded(ink, t);
            crate::text::push_text(text, &self.label.layout, position, ink, glyphs, theme);
        }
        if self.external {
            let side = self.mark_side();
            let rect = Rect {
                x: if self.left {
                    plate.x + plate.width - pad - side * 0.9
                } else {
                    x + self.label.layout.width() + self.theme.widget_pad * 0.5 * s
                },
                y: plate.y,
                width: side,
                height: plate.height,
            };
            push_icon(text, glyphs, &rect, 1.0, ink, Icon::External, theme);
        }
        if shrink != 1.0 {
            let map = slam_render::sprite::Affine::about(plate.centre(), shrink, 0.0, [0.0; 2]);
            text.transform_from(first, &map, [1.0; 4]);
        }
    }
}

#[cfg(test)]
mod busy_tests {
    use super::*;

    #[test]
    fn the_icon_turns_while_busy_and_ends_its_turn() {
        let theme = Theme::default();
        let turn = Theme::ns(theme.busy_turn_ms);
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut view = ButtonView::new(registry, theme, "Check", None);
        assert_eq!(view.icon_angle(5), 0.0);
        view.set_busy(true, 100);
        assert!(view.icon_angle(100 + turn / 2) < -3.0);
        // The answer comes at once: the turn is still made to its end.
        view.set_busy(false, 200);
        view.set_busy(false, 100 + turn / 2);
        assert!(view.icon_angle(100 + turn / 2) < -3.0);
        view.set_busy(false, 100 + turn);
        assert_eq!(view.icon_angle(100 + turn + 7), 0.0);
    }

    #[test]
    fn a_new_text_comes_in_but_a_number_counting_on_does_not() {
        let registry = Arc::new(FontRegistry::with_builtin());
        let mut view = ButtonView::new(registry, Theme::default(), "Downloading 9%", None);
        view.set_label("Downloading 10%");
        assert!(!view.label_new);
        view.set_label("Restart");
        assert!(view.label_new);
    }
}

#[cfg(test)]
mod tail_cut_tests {
    use super::*;

    fn view() -> ButtonView {
        let registry = Arc::new(FontRegistry::with_builtin());
        ButtonView::new(registry, Theme::default(), "Not selected", None)
            .left_aligned(false)
            .with_tail_cut(512)
    }

    #[test]
    fn a_path_too_wide_is_cut_from_its_start_to_fit() {
        let mut view = view();
        view.width = 200.0;
        view.lay_out();
        view.set_label("/home/someone/games/osu/Songs/a/very/deep/folder");
        assert!(view.label.text.starts_with(ELLIPSIS), "{}", view.label.text);
        assert!(view.label.text.ends_with("deep/folder"));
        assert!(view.label.layout.width() <= 200.0);
        // A text that fits stands whole.
        view.set_label("/Songs");
        assert_eq!(view.label.text, "/Songs");
    }
}
