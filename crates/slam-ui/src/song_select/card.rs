//! The song list's cards as the mockup draws them (ADR-0237): skewed rounded plates on the
//! arc, each a stack of shapes (shadow, base, art, shade, outline, glow, pattern), and the
//! white marker beside the selected ones. Shapes go out through a callback that places and
//! fades them; nothing here allocates.

use slam_render::Color;
use slam_render::atlas::AtlasRegion;
use slam_render::atlas::UvRect;
use slam_render::shape::{Gradient, Shape, ShapeKind};

use crate::menu::Rect;
use crate::theme::Theme;

/// A card's plate: the unskewed rectangle and the skew (radians) about its centre line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Plate {
    pub rect: Rect,
    pub skew: f32,
}

/// What a card is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// A set; `open` for the selected one.
    Set { open: bool },
    /// A difficulty in its colour; `lit` is how far it is the selected one (0 to 1): the
    /// selected look eases in and out as the selection moves. The shapes that show the
    /// colour use [`crate::star_colour::accent_for`] of it, which reads on the dark card.
    Difficulty { lit: f32, colour: Color },
}

/// The set's art over its plate: the image's place and size.
#[derive(Clone, Copy, Debug)]
pub(super) struct Art {
    pub region: AtlasRegion,
    pub alpha: f32,
}

fn with_alpha(colour: Color, a: f32) -> Color {
    Color { a, ..colour }
}

fn scaled(colour: Color, by: f32, a: f32) -> Color {
    Color {
        r: colour.r * by,
        g: colour.g * by,
        b: colour.b * by,
        a,
    }
}

/// The brightness of the art a shade is judged against when it is baked into a multiplier.
const SHADE_REFERENCE: f32 = 0.7;

/// The multiplier of a texture equal to laying `shade` (scaled by `by`) over it at `alpha`:
/// `texture * (1 - alpha) + shade * alpha`, taken for a texture of [`SHADE_REFERENCE`]
/// brightness. Opaque; never above 1.
fn shaded(shade: Color, by: f32, alpha: f32) -> Color {
    let channel = |c: f32| ((1.0 - alpha) + alpha * c * by / SHADE_REFERENCE).clamp(0.0, 1.0);
    Color {
        r: channel(shade.r),
        g: channel(shade.g),
        b: channel(shade.b),
        a: 1.0,
    }
}

/// The base shape of `plate`.
fn base(white: AtlasRegion, plate: &Plate, radius: f32, colour: Color) -> Shape {
    Shape {
        radius,
        skew: plate.skew,
        ..Shape::new(
            white.texture,
            white.uv,
            [plate.rect.x, plate.rect.y],
            [plate.rect.width, plate.rect.height],
            colour,
        )
    }
}

/// The part of `art` a card of `width` by `height` shows: it covers the card widened by
/// `overflow` on both sides, and the card shows the middle of that (the mockup's `cardart`).
pub(super) fn art_uv(
    art: &AtlasRegion,
    width: f32,
    height: f32,
    overflow: f32,
    skew_reach: f32,
) -> UvRect {
    let wide = width + 2.0 * overflow;
    let uv = super::view::plate_uv(
        art.uv,
        [art.size.width as f32, art.size.height as f32],
        wide,
        height,
        (0.0, 1.0),
    );
    // A skewed shape's bounding box is wider than the card by the lean.
    let keep = ((width + skew_reach) / wide).clamp(0.0, 1.0);
    let mid = (uv.u0 + uv.u1) / 2.0;
    let half = (uv.u1 - uv.u0) * keep / 2.0;
    UvRect {
        u0: mid - half,
        u1: mid + half,
        ..uv
    }
}

/// Pushes the shapes of the card in `plate` through `out`, in drawing order. `beat` (0 to 1)
/// makes the glows breathe, `pattern` is the strength of the triangles on an open card with
/// the seed of its pattern.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_card(
    out: &mut impl FnMut(&Shape),
    white: AtlasRegion,
    plate: &Plate,
    kind: Kind,
    art: Option<Art>,
    beat: f32,
    pattern: Option<(f32, u8)>,
    theme: &Theme,
    scale: f32,
) {
    let m = &theme.song_mock;
    let radius = m.card_radius * scale;
    let (bg0, bg1, bg2, bg3) = (theme.bg[0], theme.bg[1], theme.bg[2], theme.bg[3]);
    // How far the card is selected: a difficulty's amount eases, a set's is on or off.
    let lit = match kind {
        Kind::Set { open } => f32::from(u8::from(open)),
        Kind::Difficulty { lit, .. } => lit.clamp(0.0, 1.0),
    };
    let open = lit > 0.004;
    let mix = |from: Color, to: Color| Color {
        r: from.r + (to.r - from.r) * lit,
        g: from.g + (to.g - from.g) * lit,
        b: from.b + (to.b - from.b) * lit,
        a: from.a + (to.a - from.a) * lit,
    };
    let glow_colour = match kind {
        Kind::Set { .. } => theme.control_accent,
        Kind::Difficulty { colour, .. } => crate::star_colour::accent_for(colour),
    };
    // The drop shadow under the card, and a glow round an open one that breathes with the
    // beat: pink for a set, the difficulty's colour for a row.
    let (card_shadow, open_shadow) = (m.shadow_card, m.shadow_open);
    let shadow = crate::theme::Shadow {
        blur: card_shadow.blur + (open_shadow.blur - card_shadow.blur) * lit,
        drop: card_shadow.drop + (open_shadow.drop - card_shadow.drop) * lit,
        alpha: card_shadow.alpha + (open_shadow.alpha - card_shadow.alpha) * lit,
    };
    // The shape of a shadow is the dropped outline; `phase` is how far it dropped.
    let dropped = Plate {
        rect: Rect {
            y: plate.rect.y + shadow.drop * scale,
            ..plate.rect
        },
        skew: plate.skew,
    };
    out(&Shape {
        shadow: true,
        glow: shadow.blur * scale,
        phase: shadow.drop * scale,
        ..base(
            white,
            &dropped,
            radius,
            Color {
                a: shadow.alpha,
                ..Color::BLACK
            },
        )
    });
    if open && theme.effects {
        let reach = match kind {
            Kind::Set { .. } => m.glow_open,
            Kind::Difficulty { .. } => m.glow_difficulty,
        };
        let breath = m.glow_open_alpha * (0.7 + 0.3 * beat) * lit;
        out(&Shape {
            glow: reach * scale,
            ..base(white, plate, radius, with_alpha(glow_colour, breath))
        });
    }
    // The base: the card's own gradient, lit when open.
    let (from, to) = match kind {
        Kind::Set { .. } => {
            if open {
                (
                    with_alpha(theme.primary, 0.55),
                    with_alpha(scaled(bg3, 1.0, 0.9), 0.9),
                )
            } else {
                (with_alpha(bg3, 0.94), with_alpha(bg2, 0.88))
            }
        }
        Kind::Difficulty { colour, .. } => {
            let accent = crate::star_colour::accent_for(colour);
            (
                mix(with_alpha(bg2, 0.92), with_alpha(accent, 0.38)),
                mix(with_alpha(bg1, 0.86), with_alpha(bg2, 0.9)),
            )
        }
    };
    // Under full art the base would show as a light rim round the art's darker edge: it
    // gives way as the art comes in, and is not drawn at all once it is there.
    let under = match (kind, art) {
        (Kind::Set { .. }, Some(art)) => 1.0 - art.alpha,
        _ => 1.0,
    };
    if under > 0.004 {
        out(&Shape {
            gradient: Some(Gradient::Horizontal(with_alpha(to, to.a * under))),
            ..base(white, plate, radius, with_alpha(from, from.a * under))
        });
    }
    match (kind, art) {
        (Kind::Set { .. }, Some(art)) => {
            let reach = plate.rect.height * plate.skew.tan().abs();
            // The art and its shade are one layer: the shade is baked into the shape's own
            // colour, which multiplies the texture (a 2-stop gradient across the card). Two
            // translucent layers with one anti-aliased edge would leak the bright art at the
            // edge pixels as a light rim; one layer's edge pixel is never brighter than its
            // interior.
            let (from, to) = if open {
                (shaded(theme.primary, 0.4, 0.82), shaded(bg0, 1.0, 0.25))
            } else {
                (shaded(bg0, 1.0, 0.92), shaded(bg0, 1.0, 0.4))
            };
            out(&Shape {
                texture: art.region.texture,
                uv: art_uv(
                    &art.region,
                    plate.rect.width,
                    plate.rect.height,
                    m.art_overflow * scale,
                    reach,
                ),
                upright: true,
                gradient: Some(Gradient::Horizontal(with_alpha(to, art.alpha))),
                ..base(white, plate, radius, with_alpha(from, art.alpha))
            });
        }
        (Kind::Set { open: false }, None) => {
            // No art: a purple wash from the left.
            out(&Shape {
                gradient: Some(Gradient::Horizontal(with_alpha(theme.primary, 0.0))),
                ..base(white, plate, radius, with_alpha(theme.primary, 0.22))
            });
        }
        _ => {}
    }
    if open {
        if let Some((strength, seed)) = pattern {
            let ink = match kind {
                Kind::Set { .. } => Color::WHITE,
                Kind::Difficulty { colour, .. } => crate::star_colour::accent_for(colour),
            };
            out(&Shape {
                kind: ShapeKind::PatternLayer,
                pattern: strength,
                pattern_seed: seed,
                gradient: Some(Gradient::Vertical(with_alpha(ink, 0.0))),
                ..base(
                    white,
                    plate,
                    radius,
                    with_alpha(ink, theme.pattern_alpha.min(1.0) * lit),
                )
            });
        }
        out(&Shape {
            outline: m.outline * scale,
            ..base(white, plate, radius, with_alpha(glow_colour, lit))
        });
    }
    if let Kind::Difficulty { colour, .. } = kind {
        // The stripe is a band of the card's own shape along its left edge, inside its
        // rounded corners and its skew.
        out(&Shape {
            band: m.difficulty_stripe * scale,
            ..base(white, plate, radius, crate::star_colour::accent_for(colour))
        });
    }
}

/// The marker beside the card `plate` (the open set's big one, or a difficulty's small one):
/// where it stands for a card of this height and what it is.
pub(super) fn marker_rect(
    plate: &Rect,
    small: bool,
    shift: f32,
    stretch: f32,
    theme: &Theme,
    scale: f32,
) -> Rect {
    let m = &theme.song_mock;
    let (offset, width, from) = if small {
        (
            m.marker_small_offset,
            m.marker_small_width,
            m.marker_small_inset,
        )
    } else {
        (m.marker_offset, m.marker_width, m.marker_inset)
    };
    let height = plate.height * (1.0 - 2.0 * from) + stretch;
    let centre = plate.y + plate.height / 2.0 + shift;
    Rect {
        x: plate.x - offset * scale,
        y: centre - height / 2.0,
        width: width * scale,
        height: height.max(0.0),
    }
}

/// Pushes the marker at `rect`: a white bar with a white glow and, for the big one, a pink
/// one, breathing with the `beat` (0 to 1).
#[allow(clippy::too_many_arguments)]
pub(super) fn push_marker(
    out: &mut impl FnMut(&Shape),
    white: AtlasRegion,
    rect: &Rect,
    skew: f32,
    small: bool,
    beat: f32,
    animated: bool,
    theme: &Theme,
    scale: f32,
) {
    let m = &theme.song_mock;
    // Stronger on the beat, soft between; still when the animations are not full.
    let breath = if animated { 0.6 + 0.4 * beat } else { 0.8 };
    let alpha = if small { 0.8 } else { 1.0 };
    let bar = |colour: Color| Shape {
        radius: rect.width / 2.0,
        skew,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            colour,
        )
    };
    if theme.effects {
        if !small {
            out(&Shape {
                glow: m.marker_glow_pink * scale,
                ..bar(with_alpha(theme.control_accent, 0.6 * breath))
            });
        }
        out(&Shape {
            glow: if small {
                m.marker_glow_small
            } else {
                m.marker_glow
            } * scale,
            ..bar(with_alpha(
                Color::WHITE,
                if small { 0.6 } else { 0.85 } * breath,
            ))
        });
    }
    out(&bar(with_alpha(Color::WHITE, alpha)));
}

/// The marker's memory between frames: which card it was on and where it was drawn. A new
/// selection, or a card that jumped (a scroll, a filter) rather than eased, makes the marker
/// fade out at the old place and in at the new one; while the card eases it stays attached.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct MarkerMotion {
    /// The key of the card the marker is on.
    key: u64,
    /// The marker's rect, the card's centre and the time at the last frame it was drawn.
    last: Option<(Rect, f32, u64)>,
    /// Where the marker faded out from, and when the fade began.
    old: Option<Rect>,
    since: u64,
}

/// How long the marker may be out of sight (ns) and still fade out where it was.
const MARKER_STALE_NS: u64 = 120_000_000;

/// How far a card's centre may move in one frame (as a part of its height) and the marker
/// still count as attached to it.
const MARKER_ATTACHED: f32 = 0.45;

/// What the marker draws this frame: itself at `alpha` and, while changing cards, the old
/// marker where it was at its own `alpha`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MarkerFrame {
    pub alpha: f32,
    pub old: Option<(Rect, f32)>,
}

impl MarkerMotion {
    /// The marker `rect` on the card `key`, whose centre is at `card_centre` and which is
    /// `card_height` tall, at `now_ns`; a fade takes `duration_ns` (0: none). Call once per
    /// frame for the card that carries it.
    pub(super) fn follow(
        &mut self,
        key: u64,
        rect: Rect,
        card_centre: f32,
        card_height: f32,
        now_ns: u64,
        duration_ns: u64,
    ) -> MarkerFrame {
        let jumped = key != self.key
            || self.last.is_some_and(|(_, centre, _)| {
                (card_centre - centre).abs() > card_height * MARKER_ATTACHED
            });
        if jumped {
            self.old = match self.last {
                Some((old, _, at))
                    if duration_ns > 0 && now_ns.saturating_sub(at) <= MARKER_STALE_NS =>
                {
                    Some(old)
                }
                _ => None,
            };
            self.since = now_ns;
            self.key = key;
        }
        self.last = Some((rect, card_centre, now_ns));
        let t = if duration_ns == 0 {
            1.0
        } else {
            (now_ns.saturating_sub(self.since) as f32 / duration_ns as f32).clamp(0.0, 1.0)
        };
        // Smooth in and out, so neither end jumps.
        let eased = t * t * (3.0 - 2.0 * t);
        let alpha = if self.old.is_some() { eased } else { 1.0 };
        let old = self.old.filter(|_| t < 1.0).map(|r| (r, 1.0 - eased));
        if t >= 1.0 {
            self.old = None;
        }
        MarkerFrame { alpha, old }
    }
}

/// Pushes a rounded panel of `fill` at `rect` with its drop shadows (the mockup's
/// `box-shadow: 0 drop blur`): the search box, the filter boxes, the left cards, the footer.
pub(super) fn push_panel(
    out: &mut impl FnMut(&Shape),
    white: AtlasRegion,
    rect: &Rect,
    radius: f32,
    fill: Color,
    shadows: &[crate::theme::Shadow],
    scale: f32,
) {
    let shape = |colour: Color| Shape {
        radius,
        ..Shape::new(
            white.texture,
            white.uv,
            [rect.x, rect.y],
            [rect.width, rect.height],
            colour,
        )
    };
    for shadow in shadows {
        // The shape of a shadow is the dropped outline; `phase` is how far it dropped.
        let mut dropped = shape(Color {
            a: shadow.alpha,
            ..Color::BLACK
        });
        dropped.position[1] += shadow.drop * scale;
        out(&Shape {
            shadow: true,
            glow: shadow.blur * scale,
            phase: shadow.drop * scale,
            ..dropped
        });
    }
    out(&shape(fill));
}
