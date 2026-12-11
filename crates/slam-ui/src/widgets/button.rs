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

/// `a` moved `t` of the way to `b`.
pub(crate) fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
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
                mix(theme.primary, theme.bg[0], 0.25),
            ),
            theme.bg[0],
        ),
        ButtonKind::Normal | ButtonKind::Icon => {
            (step(theme.bg[2], theme.bg[3], theme.bg[1]), theme.text)
        }
        ButtonKind::Danger => (
            step(
                mix(theme.bg[2], theme.error, 0.3),
                mix(theme.bg[2], theme.error, 0.42),
                mix(theme.bg[2], theme.error, 0.2),
            ),
            mix(theme.error, Color::WHITE, 0.3),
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
}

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
            theme,
        };
        view.lay_out();
        view
    }

    /// A big button (ADR-0210): the icon and the text from the left edge, in the size of
    /// widget texts, and, if `external`, the arrow-out-of-a-box icon at the right (for what
    /// opens outside the game).
    pub fn left_aligned(mut self, external: bool) -> ButtonView {
        self.left = true;
        self.external = external;
        self.lay_out();
        self
    }

    /// Shows `text` as the label (the text of a status that changes); lays it out again.
    pub fn set_label(&mut self, text: &str) {
        if self.label.text != text {
            self.label.text.clear();
            self.label.text.push_str(text);
            self.lay_out();
        }
    }

    /// The face of the label and the mark.
    fn face(&self) -> crate::menu::view::Face {
        if self.left {
            self.theme
                .semibold_face(self.theme.widget_text_size * self.scale * 0.85)
        } else {
            self.theme.caption_face(self.scale)
        }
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
        self.type_setter
            .lay_out_ellipsis(&mut self.label, face, self.width, 1);
        if matches!(self.icon, Some(ButtonIcon::Char(_))) {
            self.type_setter.lay_out_face(&mut self.glyph, face);
        }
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
                self.theme.widget_text_size * self.scale * 0.85 * 1.3
            }
            Some(ButtonIcon::Msdf(_)) => self.theme.caption_size * self.scale * 1.3,
            None => 0.0,
        }
    }

    fn gap(&self) -> f32 {
        if self.icon.is_some() && !self.label.text.is_empty() {
            self.theme.widget_pad * 0.5 * self.scale
        } else {
            0.0
        }
    }

    /// The width of the icon, the gap and the text at the scale last drawn (or 1): what a
    /// button of this content needs without its padding.
    pub fn content_width(&self) -> f32 {
        self.icon_side() + self.gap() + self.label.layout.width()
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
        let pad = self.theme.widget_pad * layout.scale;
        let icon_only = self.label.text.is_empty();
        let width = if icon_only {
            0.0
        } else {
            let mark = if self.external {
                self.mark_side() + pad
            } else {
                0.0
            };
            (layout.bounds.width - 2.0 * pad - self.icon_side() - self.gap() - mark).max(0.0)
        };
        if layout.scale != self.scale || width != self.width {
            self.scale = layout.scale;
            self.width = width;
            self.lay_out();
        }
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
        let fill = if button.hovered || hover > 0.0 {
            mix(idle, hot, hover)
        } else {
            idle
        };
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
            let view = if button.kind == ButtonKind::Icon {
                &self.ring
            } else {
                &self.hold
            };
            view.push(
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
        if button.focused {
            push_focus_ring(shapes, white, &layout.bounds, theme, s);
        }
        let ink = faded(ink, opacity);
        let content = self.content_width();
        let mut x = if self.left {
            plate.x + pad
        } else {
            plate.x + (plate.width - content) / 2.0
        };
        let (icon_side, gap) = (self.icon_side(), self.gap());
        match self.icon {
            Some(ButtonIcon::Msdf(icon)) => {
                let rect = Rect {
                    x,
                    y: plate.y,
                    width: icon_side,
                    height: plate.height,
                };
                push_icon(text, glyphs, &rect, 1.0, ink, icon, theme);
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
        x += icon_side + gap;
        if !icon_only {
            let position = [
                x,
                plate.y + (plate.height - self.label.layout.height()) / 2.0,
            ];
            crate::text::push_text(text, &self.label.layout, position, ink, glyphs, theme);
        }
        if self.external {
            let side = self.mark_side();
            let rect = Rect {
                x: plate.x + plate.width - pad - side * 0.9,
                y: plate.y,
                width: side,
                height: plate.height,
            };
            push_icon(text, glyphs, &rect, 1.0, ink, Icon::External, theme);
        }
    }
}
