//! Reusable settings widgets: [`Toggle`], [`Slider`], [`Dropdown`], [`KeyBind`], [`Button`],
//! [`Segmented`] and the hold to confirm ([`HoldConfirm`]).
//!
//! Like the menu they are input-agnostic: the application maps keys and mouse events to
//! each widget's input enum and places the widget in a [`Rect`] of its choosing. Each widget
//! has update-side state, a `*Layout` shared by hit testing and drawing, and a draw-side
//! `*View`. Texts are given already localised and laid out only when they or the scale
//! change, never per frame.

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Gradient, Shape, ShapeBatch, ShapeKind};
use slam_render::sprite::{Sprite, SpriteBatch};
use slam_text::GlyphCache;

use crate::menu::Rect;
use crate::menu::view::Line;
use crate::theme::{Theme, faded};

pub mod badge;
pub mod button;
pub mod composition;
pub mod dropdown;
pub mod dropdown_notes;
pub mod edit;
pub(crate) mod edit_line;
pub mod focus;
pub mod hold;
pub mod keybind;
pub mod search_list;
pub mod segmented;
pub mod slider;
pub mod text_field;
pub mod tile;
pub mod toggle;
pub mod tooltip;
pub mod value_edit;
pub mod value_line;

pub use badge::{BadgeKind, BadgeView};
pub use button::{
    Button, ButtonAction, ButtonIcon, ButtonInput, ButtonKind, ButtonLayout, ButtonView, LinkTile,
};
pub use dropdown::{
    Dropdown, DropdownAction, DropdownInput, DropdownLayout, DropdownView, MAX_VISIBLE_OPTIONS,
};
pub use dropdown_notes::{LIVE_VALUES, MAX_NOTED, NoteLines, NoteValue, OptionNote, OptionNotes};
pub use edit::{EditBuffer, EditKey, Move, Selection};
pub use edit_line::{Stops, follow};
pub use focus::{
    DASHED_OUTLINE_MAX, push_changed_dot, push_dashed_outline, push_focus_ring,
    push_focus_ring_rounded,
};
pub use hold::{
    HoldAction, HoldConfirm, HoldInput, HoldLayout, HoldShape, HoldView, RING_SEGMENTS,
};
pub use keybind::{KeyBind, KeyBindAction, KeyBindInput, KeyBindLayout, KeyBindView};
pub use search_list::{
    PICKER_ROWS, PickerFrame, PickerLabels, PickerLayout, PickerTexts, PickerView, SearchList,
    picker_item_height,
};
pub use segmented::{
    MAX_SEGMENTS, Segmented, SegmentedAction, SegmentedInput, SegmentedLayout, SegmentedView,
};
pub use slider::{
    RATE_LINE_CELLS, RATE_TICK_CELLS, RateScale, RateTexts, Slider, SliderAction, SliderInput,
    SliderLayout, SliderView,
};
pub use text_field::{TextField, TextFieldAction, TextFieldInput, TextFieldLayout, TextFieldView};
pub use tile::LinkTileView;
pub use toggle::{Toggle, ToggleAction, ToggleInput, ToggleLayout, ToggleView};
pub use tooltip::{Tooltip, TooltipInput, TooltipLayout, TooltipView};
pub use value_edit::{EDIT_CAPACITY, ValueEdit};
pub use value_line::ValueLineView;

/// Bytes reserved up front in every dynamic text buffer.
pub(crate) const TEXT_CAPACITY: usize = 64;

/// A button-like element (ADR-0116, ADR-0117, ADR-0136): rounded, layered over `fill` in its own colour `tint` (see [`push_button`]); highlighted, it also
/// gets an outline of `tint`. `seed` offsets the pattern so neighbours differ; `opacity`
/// fades the whole.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tinted_button(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    theme: &Theme,
    scale: f32,
    fill: Color,
    highlighted: bool,
    seed: f32,
    opacity: f32,
    tint: Color,
) {
    push_button(
        shapes,
        white,
        rect,
        theme,
        scale,
        faded(fill, opacity),
        highlighted,
        seed,
        opacity,
        tint,
        None,
    );
}

/// A byte from a float seed, for the shader's pattern: neighbouring seeds differ.
pub(crate) fn pattern_seed(seed: f32) -> u8 {
    let bits = seed.to_bits().wrapping_mul(0x9e37_79b1);
    (bits >> 24) as u8
}

/// The soft shadow under `shape` (ADR-0136): a black glow of the same outline, dropped
/// down, as strong as the theme's shadow setting; none at strength 0. `fade` is the layer's
/// opacity.
pub(crate) fn push_shadow(
    shapes: &mut ShapeBatch,
    shape: &Shape,
    theme: &Theme,
    scale: f32,
    fade: f32,
) {
    let strength = theme.shadow;
    if strength <= 0.0 || fade <= 0.0 {
        return;
    }
    let drop = theme.shadow_offset * scale;
    shapes.push_shape(&Shape {
        position: [shape.position[0], shape.position[1] + drop],
        glow: theme.shadow_radius * scale * (0.5 + 0.5 * strength),
        shadow: true,
        phase: drop,
        pattern: 0.0,
        gradient: None,
        blend: slam_render::Blend::Alpha,
        colour: Color {
            a: (theme.shadow_alpha * strength).min(0.95) * fade,
            ..Color::rgb(0.0, 0.0, 0.0)
        },
        ..*shape
    });
}

/// [`button`] with `fill` faded already and the highlight faded by `fade`, layered like
/// lazer's beatmap panels (ADR-0136): a shadow; the flat `fill`, one colour (ADR-0210); a wash of
/// `accent` fading out to the right; with the effects on (ADR-0123), outlined triangles
/// floating up in `accent`, fading out downwards (ADR-0131), only on the beat button, the
/// song select's selected card (ADR-0210). Selected, the button
/// also brightens towards the right in `accent`, gets an outline of it and, with the effects,
/// glows: pulsing with the clock, or by `beat` (0 to 1, ADR-0167) when given.
#[allow(clippy::too_many_arguments)]
fn push_button(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    theme: &Theme,
    scale: f32,
    fill: Color,
    highlighted: bool,
    seed: f32,
    fade: f32,
    accent: Color,
    beat: Option<f32>,
) {
    let shape = Shape {
        radius: theme.button_radius * scale,
        phase: seed,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            fill,
        )
    };
    push_shadow(shapes, &shape, theme, scale, fade);
    let effects = highlighted && theme.effects;
    if effects {
        // On the beat the glow flares from half to full, as lazer's pulsing panel goes
        // from 0.4 to 0.8 (`Panel.PulsatingBox`).
        let (pulse, strength) = match beat {
            Some(beat) => (0.0, 0.5 + 0.5 * beat.clamp(0.0, 1.0)),
            None => (theme.glow_pulse, 1.0),
        };
        shapes.push_shape(&Shape {
            glow: theme.glow_width * scale,
            sheen: pulse,
            colour: faded(accent, theme.glow_alpha * fade * strength),
            ..shape
        });
    }
    shapes.push_shape(&shape);
    shapes.push_shape(&Shape {
        colour: faded(accent, theme.button_tint_alpha * fade),
        gradient: Some(Gradient::Horizontal(faded(accent, 0.0))),
        ..shape
    });
    // The triangles are the selected card's alone (ADR-0210).
    let strength = theme.pattern();
    if beat.is_some() && strength > 0.0 {
        shapes.push_shape(&Shape {
            kind: ShapeKind::PatternLayer,
            pattern: strength,
            pattern_seed: pattern_seed(seed),
            colour: faded(accent, theme.pattern_alpha.min(1.0) * fade),
            gradient: Some(Gradient::Vertical(faded(accent, 0.0))),
            ..shape
        });
    }
    if highlighted {
        shapes.push_shape(&Shape {
            colour: faded(accent, 0.0),
            gradient: Some(Gradient::Horizontal(faded(
                accent,
                theme.selection_alpha * fade,
            ))),
            blend: slam_render::Blend::Additive,
            ..shape
        });
        shapes.push_shape(&Shape {
            outline: theme.outline_width * scale,
            colour: faded(accent, fade),
            ..shape
        });
    }
}

/// A panel (ADR-0116, ADR-0117): rounded, flat.
pub(crate) fn panel(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    theme: &Theme,
    scale: f32,
    fill: Color,
    opacity: f32,
) {
    let shape = Shape {
        radius: theme.panel_radius * scale,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            faded(fill, opacity),
        )
    };
    push_shadow(shapes, &shape, theme, scale, opacity);
    shapes.push_shape(&shape);
}

/// A slide time this short or shorter is no slide at all (animations off).
const INSTANT_NS: u64 = 10_000;

/// The eased scroll of an open list (ADR-0210): the offset of its first option, followed
/// towards where the keys or the wheel put it, over the theme's slide time. It is shown as a
/// lag of at most one row behind the target, so only the rows next to the shown ones are
/// needed to draw it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ListScroll {
    anim: crate::anim::Towards,
    live: bool,
}

impl ListScroll {
    /// The next frame starts from where the target is (a list that opens, a new search).
    pub fn reset(&mut self) {
        self.live = false;
    }

    /// How many rows the shown offset trails (positive) or leads the target `first`, within
    /// one row, at `now_ns`.
    pub fn lag(&mut self, first: usize, now_ns: u64, duration_ns: u64) -> f32 {
        let ease = crate::anim::ease_out_cubic;
        let first = first as f32;
        if duration_ns <= INSTANT_NS {
            // Animations off: no frame shows the way.
            self.live = true;
            self.anim = crate::anim::Towards::rest(first, now_ns);
            return 0.0;
        }
        if !self.live {
            self.live = true;
            self.anim = crate::anim::Towards::rest(first, now_ns);
        }
        self.anim.aim(first, now_ns, duration_ns, ease);
        (self.anim.at(now_ns, duration_ns, ease) - first).clamp(-1.0, 1.0)
    }
}

/// How visible a row `height` high at `y` is between `top` and `bottom`, 0 to 1: rows
/// sliding out of a list fade instead of showing over the parts next to it.
pub(crate) fn row_fade(top: f32, bottom: f32, y: f32, height: f32) -> f32 {
    if height <= 0.0 {
        return 0.0;
    }
    let inside = (((y + height).min(bottom) - y.max(top)) / height).clamp(0.0, 1.0);
    // Shown from half in: what is more than half out would lie over the parts beside it.
    ((inside - 0.5) * 2.0).clamp(0.0, 1.0)
}

/// The thin thumb at the right edge of an open list that scrolls: `first` of `count`
/// options are above the `visible` shown in `list`, `inset` pixels from its edge. Draws
/// nothing for a list that shows everything.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_list_thumb(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    list: &Rect,
    first: f32,
    visible: usize,
    count: usize,
    inset: f32,
    colour: Color,
    scale: f32,
) {
    if count <= visible || visible == 0 || list.height <= 0.0 {
        return;
    }
    let width = 3.0 * scale;
    let margin = 4.0 * scale;
    let track = (list.height - 2.0 * margin).max(0.0);
    let thumb = (track * visible as f32 / count as f32)
        .max(14.0 * scale)
        .min(track);
    let past = (count - visible) as f32;
    let at = first.clamp(0.0, past) / past;
    let rect = Rect {
        x: list.x + list.width - inset - width / 2.0,
        y: list.y + margin + (track - thumb) * at,
        width,
        height: thumb,
    };
    rounded(shapes, white, &rect, width / 2.0, colour);
}

/// A rounded rectangle of `colour` flat: tracks, knobs, boxes.
pub(crate) fn rounded(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    radius: f32,
    colour: Color,
) {
    shapes.push_shape(&Shape {
        radius,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            colour,
        )
    });
}

/// How [`draw`] shapes a rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// Square corners, no pattern.
    Plain,
    /// [`button`]: highlighted or not, with a pattern seed; `fade` is the layer's opacity,
    /// which the highlight's outline takes too.
    Button {
        highlighted: bool,
        seed: f32,
        fade: f32,
    },
    /// [`Look::Button`] with the glow and outline in `tint` instead of the accent: a
    /// difficulty row in its star colour (ADR-0131).
    TintedButton {
        highlighted: bool,
        seed: f32,
        fade: f32,
        tint: Color,
    },
    /// A highlighted [`Look::TintedButton`] whose glow follows the music's beat, `beat` 0
    /// to 1 (the song select's selection, ADR-0167).
    BeatButton {
        seed: f32,
        fade: f32,
        tint: Color,
        beat: f32,
    },
    /// A thin strip with small corners: the colour mark on
    /// a difficulty row's left edge (ADR-0131).
    Strip,
    /// A flat rounded panel with a shadow that fades with the colour's alpha.
    Panel,
    /// A panel after lazer's wedges (ADR-0136): rounded, its fill fading towards the
    /// right, with a shadow and an outline of `outline` (none when transparent).
    Wedge { outline: Color },
    /// A five-pointed star filling the rectangle's smaller side (ADR-0136).
    Star,
    /// [`rounded`] with the button radius.
    Round,
    /// [`rounded`] with a radius of the given reference units.
    Radius(f32),
    /// Ends fully rounded: tracks, knobs, switches.
    Pill,
}

/// Draws `rect` of `colour` (already faded) the way `look` says, at `scale` pixels per
/// reference unit.
pub fn draw(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    rect: &Rect,
    colour: Color,
    look: Look,
    theme: &Theme,
    scale: f32,
) {
    match look {
        Look::Plain => fill(shapes, white, rect, colour),
        Look::Button {
            highlighted,
            seed,
            fade,
        } => push_button(
            shapes,
            white,
            rect,
            theme,
            scale,
            colour,
            highlighted,
            seed,
            fade,
            theme.accent,
            None,
        ),
        Look::TintedButton {
            highlighted,
            seed,
            fade,
            tint,
        } => push_button(
            shapes,
            white,
            rect,
            theme,
            scale,
            colour,
            highlighted,
            seed,
            fade,
            tint,
            None,
        ),
        Look::BeatButton {
            seed,
            fade,
            tint,
            beat,
        } => push_button(
            shapes,
            white,
            rect,
            theme,
            scale,
            colour,
            true,
            seed,
            fade,
            tint,
            Some(beat),
        ),
        Look::Strip => shapes.push_shape(&Shape {
            radius: (theme.button_radius * scale * 0.4).min(rect.width * 0.5),
            ..Shape::new(
                white.texture,
                white.uv,
                [rect.x, rect.y],
                [rect.width, rect.height],
                colour,
            )
        }),
        Look::Panel => {
            let shape = Shape {
                radius: theme.panel_radius * scale,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [rect.x, rect.y],
                    [rect.width, rect.height],
                    colour,
                )
            };
            push_shadow(shapes, &shape, theme, scale, colour.a.min(1.0));
            shapes.push_shape(&shape);
        }
        Look::Wedge { outline } => {
            let shape = Shape {
                radius: theme.wedge_radius * scale,
                gradient: Some(Gradient::Horizontal(Color {
                    a: colour.a * theme.wedge_fade,
                    ..colour
                })),
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [rect.x, rect.y],
                    [rect.width, rect.height],
                    colour,
                )
            };
            push_shadow(shapes, &shape, theme, scale, colour.a.min(1.0));
            shapes.push_shape(&shape);
            if outline.a > 0.0 {
                shapes.push_shape(&Shape {
                    outline: theme.outline_width * scale,
                    colour: outline,
                    gradient: None,
                    ..shape
                });
            }
        }
        Look::Star => {
            let side = rect.width.min(rect.height);
            shapes.push_shape(&Shape {
                kind: ShapeKind::Star,
                ..Shape::new(
                    white.texture,
                    white.uv,
                    [
                        rect.x + (rect.width - side) / 2.0,
                        rect.y + (rect.height - side) / 2.0,
                    ],
                    [side, side],
                    colour,
                )
            });
        }
        Look::Round => rounded(shapes, white, rect, theme.button_radius * scale, colour),
        Look::Radius(units) => rounded(shapes, white, rect, units * scale, colour),
        Look::Pill => rounded(
            shapes,
            white,
            rect,
            rect.width.min(rect.height) / 2.0,
            colour,
        ),
    }
}

/// A rectangle of `colour` (tinting the opaque white image `white`).
pub(crate) fn fill(shapes: &mut ShapeBatch, white: AtlasRegion, rect: &Rect, colour: Color) {
    let mut sprite = Sprite::new(
        white.texture,
        white.uv,
        [rect.x, rect.y],
        [rect.width, rect.height],
    );
    sprite.colour = colour;
    shapes.push(&sprite);
}

/// Where an icon's drawing is on its 24-unit grid, `[left, width]`: its outline's points and
/// the stroke round them. Worked out once per icon (it builds the outline): the first call
/// for each may allocate, later ones never.
pub(crate) fn icon_ink(icon: slam_text::Icon) -> [f32; 2] {
    static INK: std::sync::OnceLock<Vec<[f32; 2]>> = std::sync::OnceLock::new();
    let all = INK.get_or_init(|| {
        slam_text::Icon::ALL
            .iter()
            .map(|i| {
                let [x0, _, x1, _] = i.bounds();
                [x0 - 1.0, x1 - x0 + 2.0]
            })
            .collect()
    });
    all.get(usize::from(icon.id()))
        .copied()
        .unwrap_or([0.0, 24.0])
}

/// How far from the middle of its square an icon's drawing is moved to look centred there, as
/// parts of the square's side. As [`icon_ink`], only the first call may allocate.
pub(crate) fn icon_centring(icon: slam_text::Icon) -> [f32; 2] {
    static OFF: std::sync::OnceLock<Vec<[f32; 2]>> = std::sync::OnceLock::new();
    let all = OFF.get_or_init(|| {
        slam_text::Icon::ALL
            .iter()
            .map(|i| {
                let [x0, y0, x1, y1] = i.bounds();
                [0.5 - (x0 + x1) / 48.0, 0.5 - (y0 + y1) / 48.0]
            })
            .collect()
    });
    all.get(usize::from(icon.id())).copied().unwrap_or([0.0; 2])
}

/// Half the height of capital letters in an em: the middle of a line of text, as the eye
/// takes it, is this far over its baseline.
const CAP_HALF: f32 = 0.35;

/// Where the top of `layout` goes so that the middle of its capitals (the baseline and the
/// font's cap height, not the line box with its room for descenders) is on `centre`.
pub(crate) fn optical_top(layout: &slam_text::Layout, centre: f32) -> f32 {
    let baseline = layout
        .lines()
        .first()
        .map_or(layout.height() / 2.0, |line| line.baseline);
    centre - (baseline - CAP_HALF * layout.font_size())
}

/// Draws `line` inside `rect`, vertically centred, `pad` from the left edge.
pub(crate) fn push_left(
    batch: &mut SpriteBatch,
    line: &Line,
    rect: &Rect,
    pad: f32,
    colour: Color,
    glyphs: &mut GlyphCache,
    theme: &Theme,
) {
    let position = [
        rect.x + pad,
        rect.y + (rect.height - line.layout.height()) / 2.0,
    ];
    crate::text::push_text(batch, &line.layout, position, colour, glyphs, theme);
}

/// A small cross drawn from two round-ended strokes.
pub(crate) fn push_cross(
    shapes: &mut ShapeBatch,
    white: AtlasRegion,
    centre: [f32; 2],
    side: f32,
    ink: Color,
) {
    let thickness = side * 0.20;
    for rotation in [-std::f32::consts::FRAC_PI_4, std::f32::consts::FRAC_PI_4] {
        let from = shapes.len();
        shapes.push_shape(&Shape {
            radius: thickness / 2.0,
            ..Shape::new(
                white.texture,
                white.uv,
                [centre[0] - side / 2.0, centre[1] - thickness / 2.0],
                [side, thickness],
                ink,
            )
        });
        shapes.transform_from(
            from,
            &slam_render::sprite::Affine::about(centre, 1.0, rotation, [0.0; 2]),
            [1.0; 4],
        );
    }
}

/// Draws `line` inside `rect`, vertically centred, `pad` from the right edge.
pub(crate) fn push_right(
    batch: &mut SpriteBatch,
    line: &Line,
    rect: &Rect,
    pad: f32,
    colour: Color,
    glyphs: &mut GlyphCache,
    theme: &Theme,
) {
    let position = [
        rect.x + rect.width - pad - line.layout.width(),
        rect.y + (rect.height - line.layout.height()) / 2.0,
    ];
    crate::text::push_text(batch, &line.layout, position, colour, glyphs, theme);
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_text;

#[cfg(test)]
mod look_tests {
    use slam_render::atlas::UvRect;
    use slam_render::hal::Origin;
    use slam_render::textures::TextureId;

    use super::*;

    #[test]
    fn a_highlight_fades_with_its_layer() {
        let theme = Theme::default().with_shadow(0.0);
        let look = Look::Button {
            highlighted: true,
            seed: 0.0,
            fade: 0.25,
        };
        let quads = quads(&theme, Color::WHITE, look);
        // The glow, the fill, the wash, the brightening, the outline.
        assert_eq!(quads.len(), 5, "{quads:?}");
        let glow = quads[0];
        assert!(glow.edge < 0.0, "a glow");
        assert!(
            (glow.colour[3] - theme.accent.a * theme.glow_alpha * 0.25).abs() < 1e-6,
            "{glow:?}"
        );
        let outline = quads[4];
        assert!(outline.edge > 0.0);
        assert!((outline.colour[3] - theme.accent.a * 0.25).abs() < 1e-6);
        // Without the effects: no glow.
        let flat = theme.with_effects(false);
        let quads = super::look_tests::quads(&flat, Color::WHITE, look);
        assert_eq!(quads.len(), 4, "{quads:?}");
        assert!(quads.iter().all(|q| q.sheen == 0.0 && q.pattern == 0.0));
    }

    #[test]
    fn a_shadow_drops_under_a_button_as_strong_as_the_setting() {
        let look = Look::Button {
            highlighted: false,
            seed: 0.0,
            fade: 1.0,
        };
        let theme = Theme::default();
        let shadowed = quads(&theme, theme.button_fill, look);
        let shadow = shadowed[0];
        assert!(shadow.edge < 0.0, "a glow");
        assert_eq!(shadow.colour[..3], [0.0, 0.0, 0.0]);
        assert!((shadow.colour[3] - theme.shadow_alpha).abs() < 1e-6);
        // Dropped below the fill.
        assert!(shadow.middle > shadowed[1].middle);
        let strong = quads(&theme.with_shadow(2.0), theme.button_fill, look)[0];
        assert!(strong.colour[3] > shadow.colour[3]);
        assert!(strong.edge < shadow.edge, "wider");
        let none = quads(&theme.with_shadow(0.0), theme.button_fill, look);
        assert_eq!(none.len(), shadowed.len() - 1);
        // Panels cast one too.
        let panel = quads(&theme, theme.settings_panel_fill, Look::Panel);
        assert_eq!(panel.len(), 2);
        assert_eq!(panel[0].colour[..3], [0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_button_washes_in_its_tint_fading_to_the_right_and_its_fill_is_flat() {
        let theme = Theme::default().with_shadow(0.0);
        let tint = Color::rgb(0.9, 0.2, 0.3);
        let look = Look::TintedButton {
            highlighted: false,
            seed: 0.0,
            fade: 1.0,
            tint,
        };
        let quads = quads(&theme, theme.button_fill, look);
        let (fill, wash) = (quads[0], quads[1]);
        assert_eq!(quads.len(), 2, "flat: no triangles");
        // Corners: top left, top right, bottom right, bottom left.
        assert_eq!(fill.right_colour, fill.colour);
        assert_eq!(fill.bottom_colour, fill.colour);
        assert_eq!(wash.colour[..3], [tint.r, tint.g, tint.b]);
        assert!(wash.colour[3] > wash.right_colour[3]);
    }

    /// One quad as drawn: its kind, edge (negative: a glow), top-left colour, the colours of
    /// its top-right and bottom-left corners, effects and vertical middle.
    #[derive(Clone, Copy, Debug)]
    pub(super) struct Quad {
        pub kind: ShapeKind,
        pub edge: f32,
        pub colour: [f32; 4],
        pub right_colour: [f32; 4],
        pub bottom_colour: [f32; 4],
        pub sheen: f32,
        pub pattern: f32,
        pub middle: f32,
    }

    pub(super) fn quads(theme: &Theme, colour: Color, look: Look) -> Vec<Quad> {
        let mut shapes = ShapeBatch::new();
        draw(&mut shapes, white(), &RECT, colour, look, theme, 1.0);
        shapes
            .vertices()
            .chunks(4)
            .map(|v| {
                let (sheen, pattern, _, kind) = slam_render::shape::unpack_effects(v[0].params[2]);
                Quad {
                    kind,
                    edge: v[0].params[1],
                    colour: v[0].colour,
                    right_colour: v[1].colour,
                    bottom_colour: v[3].colour,
                    sheen,
                    pattern,
                    middle: (v[0].position[1] + v[3].position[1]) / 2.0,
                }
            })
            .collect()
    }

    fn white() -> AtlasRegion {
        AtlasRegion {
            texture: TextureId(0),
            origin: Origin::new(0, 0),
            size: slam_render::Extent::new(1, 1),
            uv: UvRect::FULL,
        }
    }

    const RECT: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
    };

    /// The strongest pattern among the quads drawn.
    fn pattern_of(theme: &Theme, colour: Color, look: Look) -> f32 {
        // The shadow's flag (a glow) is not a pattern.
        quads(theme, colour, look)
            .iter()
            .filter(|q| q.edge >= 0.0)
            .map(|q| q.pattern)
            .fold(0.0, f32::max)
    }

    /// The opacity of the triangles' layer, and its pattern strength.
    fn triangles_of(theme: &Theme, colour: Color, look: Look) -> (f32, f32) {
        let quads = quads(theme, colour, look);
        let layer = quads
            .iter()
            .find(|q| q.kind == ShapeKind::PatternLayer)
            .expect("a triangles layer");
        (layer.colour[3], layer.pattern)
    }

    #[test]
    fn only_the_beat_button_has_the_triangles() {
        let theme = Theme::default();
        let button = |highlighted| Look::Button {
            highlighted,
            seed: 0.4,
            fade: 1.0,
        };
        for look in [
            button(false),
            button(true),
            Look::Panel,
            Look::Round,
            Look::Strip,
            Look::Wedge {
                outline: Color::WHITE,
            },
        ] {
            assert_eq!(pattern_of(&theme, theme.button_fill, look), 0.0, "{look:?}");
        }
        let beat = Look::BeatButton {
            seed: 0.4,
            fade: 1.0,
            tint: Color::WHITE,
            beat: 0.5,
        };
        let (alpha, strength) = triangles_of(&theme, theme.button_fill, beat);
        // The shader's byte packing rounds it.
        assert!((strength - theme.pattern_card).abs() < 0.01, "{strength}");
        assert!(alpha > 0.0);
        let quads = quads(&theme, theme.button_fill, beat);
        let layer = quads
            .iter()
            .find(|q| q.kind == ShapeKind::PatternLayer)
            .unwrap();
        // They fade out downwards.
        assert!(layer.colour[3] > layer.bottom_colour[3]);
    }

    #[test]
    fn without_effects_there_is_no_pattern() {
        let flat = Theme::default().with_effects(false);
        assert_eq!(flat.pattern(), 0.0);
        for look in [
            Look::Button {
                highlighted: true,
                seed: 0.4,
                fade: 1.0,
            },
            Look::BeatButton {
                seed: 0.1,
                fade: 1.0,
                tint: Color::WHITE,
                beat: 1.0,
            },
        ] {
            assert_eq!(pattern_of(&flat, flat.button_hover_fill, look), 0.0);
        }
    }

    #[test]
    fn neighbouring_buttons_get_different_pattern_seeds() {
        let seeds: Vec<u8> = (0..6).map(|i| pattern_seed(i as f32 * 0.37)).collect();
        for (i, a) in seeds.iter().enumerate() {
            assert!(!seeds[i + 1..].contains(a), "{seeds:?}");
        }
    }

    #[test]
    fn a_tinted_button_glows_and_is_outlined_in_its_tint() {
        let theme = Theme::default().with_shadow(0.0);
        let tint = Color::rgb(0.9, 0.2, 0.3);
        let look = Look::TintedButton {
            highlighted: true,
            seed: 0.0,
            fade: 1.0,
            tint,
        };
        let quads = quads(&theme, Color::WHITE, look);
        let (glow, outline) = (quads[0], quads[quads.len() - 1]);
        assert_eq!(glow.colour[..3], [tint.r, tint.g, tint.b]);
        assert_eq!(outline.colour[..3], [tint.r, tint.g, tint.b]);
        // The glow and the outline carry no pattern.
        assert_eq!(glow.pattern, 0.0);
        assert_eq!(outline.pattern, 0.0);
    }
}
