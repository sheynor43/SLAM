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
    /// A difficulty in its colour; `open` for the selected one.
    Difficulty { open: bool, colour: Color },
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
    let open = matches!(
        kind,
        Kind::Set { open: true } | Kind::Difficulty { open: true, .. }
    );
    let glow_colour = match kind {
        Kind::Set { .. } => theme.control_accent,
        Kind::Difficulty { colour, .. } => colour,
    };
    // The drop shadow under the card, and a glow round an open one that breathes with the
    // beat: pink for a set, the difficulty's colour for a row.
    let shadow = if open { m.shadow_open } else { m.shadow_card };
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
    if open {
        let reach = match kind {
            Kind::Set { .. } => m.glow_open,
            Kind::Difficulty { .. } => m.glow_difficulty,
        };
        let breath = m.glow_open_alpha * (0.7 + 0.3 * beat);
        out(&Shape {
            glow: reach * scale,
            ..base(white, plate, radius, with_alpha(glow_colour, breath))
        });
    }
    // The base: the card's own gradient, lit when open.
    let (from, to) = match (kind, open) {
        (Kind::Set { .. }, false) => (with_alpha(bg3, 0.94), with_alpha(bg2, 0.88)),
        (Kind::Set { .. }, true) => (
            with_alpha(theme.primary, 0.55),
            with_alpha(scaled(bg3, 1.0, 0.9), 0.9),
        ),
        (Kind::Difficulty { .. }, false) => (with_alpha(bg2, 0.92), with_alpha(bg1, 0.86)),
        (Kind::Difficulty { colour, .. }, true) => (with_alpha(colour, 0.38), with_alpha(bg2, 0.9)),
    };
    out(&Shape {
        gradient: Some(Gradient::Horizontal(to)),
        ..base(white, plate, radius, from)
    });
    match (kind, art) {
        (Kind::Set { .. }, Some(art)) => {
            let reach = plate.rect.height * plate.skew.tan().abs();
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
                ..base(white, plate, radius, with_alpha(Color::WHITE, art.alpha))
            });
            // The shade that keeps the text readable.
            let (from, to) = if open {
                (
                    scaled(theme.primary, 0.4, 0.82 * art.alpha),
                    with_alpha(bg0, 0.25 * art.alpha),
                )
            } else {
                (
                    with_alpha(bg0, 0.92 * art.alpha),
                    with_alpha(bg0, 0.4 * art.alpha),
                )
            };
            out(&Shape {
                gradient: Some(Gradient::Horizontal(to)),
                ..base(white, plate, radius, from)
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
                Kind::Difficulty { colour, .. } => colour,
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
                    with_alpha(ink, theme.pattern_alpha.min(1.0)),
                )
            });
        }
        out(&Shape {
            outline: m.outline * scale,
            ..base(white, plate, radius, glow_colour)
        });
    }
    if let Kind::Difficulty { colour, open } = kind {
        // The stripe down the left edge.
        // A clean stripe inside the card's rounded, skewed shape: it stands in from the top
        // and bottom so its corners clear the card's own, and from the outline of an open
        // card; it leans with the card.
        let inset = if open { m.outline * scale } else { 0.0 };
        let rise = m.stripe_inset * scale;
        let stripe = Plate {
            rect: Rect {
                x: plate.rect.x + inset,
                y: plate.rect.y + rise,
                width: m.difficulty_stripe * scale,
                height: (plate.rect.height - 2.0 * rise).max(0.0),
            },
            skew: plate.skew,
        };
        out(&base(
            white,
            &stripe,
            m.difficulty_stripe * scale / 2.0,
            colour,
        ));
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

/// How far a marker lags its card `elapsed_ns` after the selection changed, as a part of
/// the distance it had (a critically damped spring: quick at first, never swinging back);
/// 0 once `duration_ns` is over.
pub(super) fn spring(elapsed_ns: u64, duration_ns: u64) -> f32 {
    if duration_ns == 0 || elapsed_ns >= duration_ns {
        return 0.0;
    }
    // Critically damped, so it never swings back through its card: (1 + k t) e^(-k t),
    // cut to end exactly at the duration.
    let t = elapsed_ns as f32 / duration_ns as f32;
    let k: f32 = 9.0;
    let end = (1.0 + k) * (-k).exp();
    (((1.0 + k * t) * (-k * t).exp()) - end).max(0.0) / (1.0 - end)
}
/// The marker's memory between frames: which card it was on and where it was drawn, so a
/// new selection starts it from there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct MarkerMotion {
    /// The key of the card the marker is on.
    key: u64,
    /// Where its centre was and how tall it was at the last frame, and when.
    last: Option<([f32; 2], u64)>,
    /// The lag it had when the card changed: centre y and height, pixels.
    from: [f32; 2],
    since: u64,
}

/// How long the marker may be out of sight (ns) and still start its slide where it was.
const MARKER_STALE_NS: u64 = 120_000_000;

impl MarkerMotion {
    /// The marker's centre shift and stretch for the card `key` now standing with its
    /// centre at `card_centre`, the marker `height` tall, `now_ns`. The slide starts where
    /// the marker was drawn last, held inside `band` (the list's visible part) so a card
    /// that left the view starts it from the nearest edge. Call once per frame for the
    /// card that carries it.
    pub(super) fn follow(
        &mut self,
        key: u64,
        card_centre: f32,
        height: f32,
        now_ns: u64,
        duration_ns: u64,
        band: [f32; 2],
    ) -> (f32, f32) {
        if key != self.key {
            // The marker starts where it was drawn last, if that was just now.
            self.from = match self.last {
                Some(([centre, old], at))
                    if duration_ns > 0 && now_ns.saturating_sub(at) <= MARKER_STALE_NS =>
                {
                    let half = old.max(height) / 2.0;
                    let centre = centre.clamp(band[0] + half, (band[1] - half).max(band[0] + half));
                    [centre - card_centre, old - height]
                }
                _ => [0.0, 0.0],
            };
            self.key = key;
            self.since = now_ns;
        }
        let lag = spring(now_ns.saturating_sub(self.since), duration_ns);
        let (shift, stretch) = (self.from[0] * lag, self.from[1] * lag);
        self.last = Some(([card_centre + shift, height + stretch], now_ns));
        (shift, stretch)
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
