//! Bubbles: every judgement but a slider's own and a spinner's ticks leaves a bubble that
//! swells with the combo and pops (lazer's `OsuModBubbles`). The judgements are hidden.

use slam_osu::judgement::Judgement;
use slam_osu::objects::OsuHitObjectKind;
use slam_osu::rules::OsuRules;
use slam_osu::{Beatmap, Vec2};
use slam_render::atlas::AtlasRegion;
use slam_render::shape::{Shape, ShapeBatch};
use slam_render::{Blend, Color};

use crate::circles::{to_linear, to_srgb};
use crate::playfield::PlayfieldLayout;
use crate::ring::EventRing;

/// Bubbles alive at once: lazer's pool of 100 grows as it needs, and a bubble lives up to
/// about 8 s (AR 0), so the ring is larger; past it the oldest bubbles go early.
pub const MAX_BUBBLES: usize = 256;
/// Shapes a bubble draws: its shadow, its body and its border.
pub const MAX_BUBBLE_SHAPES: usize = MAX_BUBBLES * 3;

/// A bubble: where and when a judgement left it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bubble {
    /// Game time of the judgement, ms.
    pub time: f64,
    /// Where it is, in osu!pixels.
    pub position: Vec2,
    /// The judged object, whose combo colour the bubble takes.
    pub object: u32,
    /// Whether the judgement was a hit: a miss leaves a black bubble.
    pub hit: bool,
    /// The scale it swells to: 1.25, 0.005 more for each combo before the judgement, at
    /// most 1.75.
    pub max_size: f32,
}

/// The bubbles of the play.
pub type BubbleRing = EventRing<Bubble, MAX_BUBBLES>;

/// Where Bubbles puts the bubbles of a beatmap's judgements, and how large and long-lived
/// they are. Made off the hot path.
#[derive(Debug, Clone, PartialEq)]
pub struct BubbleSource {
    /// Per object: where its own judgement leaves a bubble (`None`: a slider's), and where
    /// its nested positions start.
    objects: Vec<(Option<Vec2>, u32, u32)>,
    /// The nested objects' positions (a spinner has none: its ticks leave nothing).
    nested: Vec<Vec2>,
    pub looks: BubbleLooks,
}

/// The size and life of the bubbles, from the beatmap's first object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BubbleLooks {
    /// The diameter a bubble starts at, osu!pixels: 1.9 radii.
    pub size: f32,
    /// The whole life of a bubble, ms: `1700 + (2 × preempt)^1.07`.
    pub duration: f64,
}

impl BubbleSource {
    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBubbles.cs (ApplyToDrawableRuleset, getPosition)
    /// The bubbles of `beatmap`, with its mods applied; `None` without objects.
    pub fn new(beatmap: &Beatmap) -> Option<BubbleSource> {
        let first = beatmap.hit_objects.first()?;
        let fade = first.defaults.time_preempt * 2.0;
        let looks = BubbleLooks {
            size: first.defaults.radius() as f32 * 1.90,
            duration: 1700.0 + fade.powf(f64::from(1.07f32)),
        };
        let mut objects = Vec::with_capacity(beatmap.hit_objects.len());
        let mut nested = Vec::new();
        for object in &beatmap.hit_objects {
            let start = nested.len() as u32;
            let own = match &object.kind {
                // A circle's drawable stands at its stacked position.
                OsuHitObjectKind::Circle => Some(object.stacked_position()),
                OsuHitObjectKind::Slider(slider) => {
                    // The head, ticks, repeats and tail at their unstacked positions.
                    nested.extend(slider.nested.iter().map(|n| n.position));
                    None
                }
                OsuHitObjectKind::Spinner(_) => Some(object.position),
            };
            objects.push((own, start, nested.len() as u32 - start));
        }
        Some(BubbleSource {
            objects,
            nested,
            looks,
        })
    }

    /// The bubble `judgement` leaves at the combo before it, `combo`; `None` for a slider's
    /// own judgement and a spinner's ticks. A circle's moves with a mod's motion.
    pub fn bubble(&self, judgement: &Judgement, combo: u32, rules: &OsuRules) -> Option<Bubble> {
        let index = judgement.object.index;
        let &(own, start, len) = self.objects.get(index as usize)?;
        let position = match judgement.object.nested {
            None => own? + rules.drawn_offset(index, judgement.time),
            Some(k) if k < len => self.nested[(start + k) as usize],
            Some(_) => return None,
        };
        Some(Bubble {
            time: judgement.time,
            position,
            object: index,
            hit: judgement.result.is_hit(),
            // Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBubbles.cs (ApplyToScoreProcessor)
            max_size: 1.75f32.min((1.25 + 0.005 * f64::from(combo)) as f32),
        })
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs (OutQuint, OutCirc)
fn out_quint(t: f64) -> f64 {
    let t = t - 1.0;
    t * t * t * t * t + 1.0
}

fn out_circ(t: f64) -> f64 {
    let t = t - 1.0;
    (1.0 - t * t).sqrt()
}

// Ported from osu-framework 2026.921.1: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs (Darken)
fn darken(colour: Color, amount: f32) -> Color {
    let scalar = (1.0 + amount).max(1.0);
    Color {
        r: colour.r / scalar,
        g: colour.g / scalar,
        b: colour.b / scalar,
        a: colour.a,
    }
}

// Ported from osu-framework 2026.921.1: osu.Framework/Utils/Interpolation.cs (ValueAt, Color4)
/// `from` to `to` at `t`, in linear light.
fn mix(from: Color, to: Color, t: f32) -> Color {
    let lerp = |a: f32, b: f32| to_srgb(to_linear(a) + t * (to_linear(b) - to_linear(a)));
    Color {
        r: lerp(from.r, to.r),
        g: lerp(from.g, to.g),
        b: lerp(from.b, to.b),
        a: from.a + t * (to.a - from.a),
    }
}

/// How a bubble looks at its `age`: its scale, alpha, body colour and border (width in its
/// own units before the scale, colour); `None` once popped.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pose {
    scale: f32,
    alpha: f32,
    body: Color,
    border: Option<(f32, Color)>,
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game.Rulesets.Osu/Mods/OsuModBubbles.cs (BubbleDrawable.PrepareForUse)
fn pose(bubble: &Bubble, looks: &BubbleLooks, accent: Color, age: f64) -> Option<Pose> {
    let duration = looks.duration;
    if !(0.0..duration).contains(&age) {
        return None;
    }
    let max = f64::from(bubble.max_size);
    let swell = duration * f64::from(0.8f32);
    let pop = duration * f64::from(0.2f32);
    let (scale, alpha) = if age < swell {
        (1.0 + (max - 1.0) * age / swell, 1.0)
    } else {
        let t = (age - swell) / pop;
        (max + (max * 1.5 - max) * out_quint(t), 1.0 - out_circ(t))
    };
    // A hit is white over its darker combo colour; a miss is black.
    let darker = darken(accent, 0.1);
    let body = if bubble.hit {
        darker
    } else {
        Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        }
    };
    // The ripple: a white border as thick as a 3.5th of the bubble thins to 2 units and
    // takes the darker colour, then goes.
    let ripple = duration * 0.3;
    let border = (bubble.hit && age < ripple).then(|| {
        let t = out_quint(age / ripple) as f32;
        let from = looks.size / 3.5;
        (from + (2.0 - from) * t, mix(Color::WHITE, darker, t))
    });
    Some(Pose {
        scale: scale as f32,
        alpha: alpha as f32,
        body,
        border,
    })
}

/// Writes the bubbles of `ring` at game `time`, in the combo colours `colour` gives by
/// object. Allocation-free once `shapes` has room for [`MAX_BUBBLE_SHAPES`].
pub fn push_bubbles(
    shapes: &mut ShapeBatch,
    layout: &PlayfieldLayout,
    ring: &BubbleRing,
    looks: &BubbleLooks,
    time: f64,
    colour: impl Fn(u32) -> Color,
    white: AtlasRegion,
) {
    for bubble in ring.since(0) {
        let Some(pose) = pose(bubble, looks, colour(bubble.object), time - bubble.time) else {
            continue;
        };
        let scale = pose.scale * layout.scale();
        let size = looks.size * scale;
        let at = layout.to_window(bubble.position);
        let shape = |colour: Color| {
            let mut shape = Shape::new(
                white.texture,
                white.uv,
                [at.x - size / 2.0, at.y - size / 2.0],
                [size, size],
                Color {
                    a: colour.a * pose.alpha,
                    ..colour
                },
            );
            shape.radius = size / 2.0;
            shape.blend = Blend::Alpha;
            shape
        };
        // A faint shadow round the edge (`EdgeEffect`, radius 3).
        let mut shadow = shape(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.05,
        });
        shadow.shadow = true;
        shadow.glow = 3.0 * scale;
        shapes.push_shape(&shadow);
        shapes.push_shape(&shape(pose.body));
        if let Some((width, colour)) = pose.border {
            let mut border = shape(colour);
            border.outline = width * scale;
            shapes.push_shape(&border);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looks() -> BubbleLooks {
        BubbleLooks {
            size: 60.0,
            duration: 1000.0,
        }
    }

    fn bubble(hit: bool) -> Bubble {
        Bubble {
            time: 0.0,
            position: Vec2::new(100.0, 100.0),
            object: 0,
            hit,
            max_size: 1.5,
        }
    }

    #[test]
    fn a_bubble_swells_then_pops() {
        let red = Color {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let p = pose(&bubble(true), &looks(), red, 0.0).unwrap();
        assert_eq!((p.scale, p.alpha), (1.0, 1.0));
        assert_eq!(p.body.r, 1.0 / 1.1);
        let (width, colour) = p.border.unwrap();
        assert_eq!((width, colour), (60.0 / 3.5, Color::WHITE));
        // Linearly to its size at 0.8 of its life, the border gone after 0.3.
        let p = pose(&bubble(true), &looks(), red, 400.0).unwrap();
        assert!((p.scale - 1.25).abs() < 1e-3, "{}", p.scale);
        assert!(p.border.is_none());
        // Then half as large again, fading out, and gone at the end.
        let p = pose(&bubble(true), &looks(), red, 999.0).unwrap();
        assert!(p.scale > 2.2 && p.alpha < 0.1, "{p:?}");
        assert!(pose(&bubble(true), &looks(), red, 1000.0).is_none());
        // A miss is black, without a border.
        let p = pose(&bubble(false), &looks(), red, 0.0).unwrap();
        assert_eq!((p.body.r, p.body.g, p.border), (0.0, 0.0, None));
    }

    #[test]
    fn the_combo_swells_bubbles_up_to_a_limit() {
        let map = slam_osu::Beatmap::decode(
            b"osu file format v14\n\n[Difficulty]\nCircleSize:4\nApproachRate:9\n\n\
              [TimingPoints]\n0,300,4,2,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n",
        )
        .unwrap();
        let source = BubbleSource::new(&map).unwrap();
        // CS 4: a radius of about 36.5 osu!pixels; AR 9: a 600 ms preempt.
        let radius = map.hit_objects[0].defaults.radius() as f32;
        assert!((radius - 36.5).abs() < 0.05);
        assert_eq!(source.looks.size, radius * 1.9);
        assert!((source.looks.duration - (1700.0 + 1200f64.powf(f64::from(1.07f32)))).abs() < 1e-9);
        let rules = OsuRules::new(&map, &slam_osu::ModSet::default());
        let judgement = Judgement {
            object: slam_osu::judgement::ObjectRef {
                index: 0,
                nested: None,
            },
            time: 1000.0,
            result: slam_osu::judgement::HitResult::Great,
            max_result: slam_osu::judgement::HitResult::Great,
            keeps_combo: true,
        };
        let b = source.bubble(&judgement, 0, &rules).unwrap();
        assert_eq!(
            (b.position, b.max_size, b.hit),
            (Vec2::new(100.0, 100.0), 1.25, true)
        );
        assert_eq!(
            source.bubble(&judgement, 400, &rules).unwrap().max_size,
            1.75
        );
    }
}
