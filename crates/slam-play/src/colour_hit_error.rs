//! Lazer's `ColourHitErrorMeter`: the last judgements as a column of coloured dots.

use slam_osu::judgement::{HitResult, Judgement};
use slam_render::Color;
use slam_render::sprite::{Sprite, SpriteBatch};
use slam_ui::hud_layout::LayoutElement;

use crate::circles::{Easing, value_at};
use crate::hit_error::{MeterTextures, colour_for};
use crate::ring::EventRing;

/// A judgement the meter shows, at its gameplay time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Judged {
    pub time: f64,
    pub result: HitResult,
}

impl Default for Judged {
    fn default() -> Self {
        Judged {
            time: 0.0,
            result: HitResult::None,
        }
    }
}

impl Judged {
    /// What the meter shows of `judgement`: every scored result but a bonus.
    // Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/ColourHitErrorMeter.cs (OnNewJudgement)
    pub fn of(judgement: &Judgement) -> Option<Judged> {
        let result = judgement.result;
        (result.is_scorable() && !result.is_bonus()).then_some(Judged {
            time: judgement.time,
            result,
        })
    }
}

/// How many a snapshot keeps between two frames: it is copied every tick.
const JUDGED_RING_CAPACITY: usize = 32;

/// The judgements the meter shows, newest last.
pub type JudgedRing = EventRing<Judged, JUDGED_RING_CAPACITY>;

// Ported from osu!lazer 2026.1005.0-lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/ColourHitErrorMeter.cs
const ANIMATION_DURATION: f64 = 200.0;
const SIZE: f32 = 8.0;
/// The most dots: lazer's most and those fading out.
pub const MAX_DOTS: usize = 80;

/// The meter's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColourLook {
    pub count: usize,
    pub spacing: f32,
    pub square: bool,
}

impl Default for ColourLook {
    fn default() -> Self {
        ColourLook {
            count: 20,
            spacing: 2.0,
            square: false,
        }
    }
}

impl ColourLook {
    /// The settings of `element`, named as lazer writes them.
    pub fn of(element: &LayoutElement) -> ColourLook {
        let default = ColourLook::default();
        let get = |key: &str| element.properties.get(key);
        let number = |key: &str| get(key).and_then(|v| v.as_f64());
        ColourLook {
            count: number("judgement_count").map_or(default.count, |v| v.clamp(1.0, 50.0) as usize),
            spacing: number("judgement_spacing")
                .map_or(default.spacing, |v| v.clamp(0.0, 10.0) as f32),
            square: get("judgement_shape").and_then(|v| v.as_u64()) == Some(1),
        }
    }
}

/// A dot; its place moves down as newer ones come.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dot {
    judged: Judged,
    /// Places moved: from, to (rows) and when the last move started.
    from: f32,
    to: f32,
    start: f64,
    /// When it left the last row.
    removed: Option<f64>,
}

impl Dot {
    fn row(&self, time: f64) -> f32 {
        let end = self.start + ANIMATION_DURATION;
        if time >= end {
            return self.to;
        }
        let time = time.max(self.start);
        value_at(time, self.from, self.to, self.start, end, Easing::OutQuint)
    }
}

/// The meter of a play on the draw side.
#[derive(Debug, Clone)]
pub struct ColourErrorView {
    look: ColourLook,
    /// Oldest first.
    dots: [Dot; MAX_DOTS],
    len: usize,
    seen: u64,
    restarts: u32,
}

impl ColourErrorView {
    pub fn new(look: ColourLook) -> Self {
        let dot = Dot {
            judged: Judged::default(),
            from: 0.0,
            to: 0.0,
            start: 0.0,
            removed: None,
        };
        ColourErrorView {
            look,
            dots: [dot; MAX_DOTS],
            len: 0,
            seen: 0,
            restarts: 0,
        }
    }

    pub fn size(&self, scale: f32) -> [f32; 2] {
        let rows = self.look.count as f32;
        let height = rows * (SIZE + self.look.spacing) - self.look.spacing;
        [SIZE * scale, height * scale]
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Takes the new judgements of `ring` and drops the dots gone by game `time`.
    pub fn update(&mut self, ring: &JudgedRing, restarts: u32, time: f64) {
        if restarts != self.restarts {
            self.restarts = restarts;
            self.clear();
        }
        for &judged in ring.since(self.seen) {
            let now = judged.time;
            self.expire(now);
            if self.len == MAX_DOTS {
                self.dots.copy_within(1.., 0);
                self.len -= 1;
            }
            for dot in &mut self.dots[..self.len] {
                dot.from = dot.row(now);
                dot.to += 1.0;
                dot.start = now;
            }
            self.dots[self.len] = Dot {
                judged,
                from: 0.0,
                to: 0.0,
                start: now,
                removed: None,
            };
            self.len += 1;
            let left = self.dots[..self.len].iter().filter(|d| d.removed.is_none());
            if left.count() > self.look.count
                && let Some(oldest) = self.dots[..self.len]
                    .iter_mut()
                    .find(|d| d.removed.is_none())
            {
                oldest.removed = Some(now);
            }
        }
        self.seen = ring.written();
        self.expire(time);
    }

    fn expire(&mut self, time: f64) {
        let gone = |d: &Dot| d.removed.is_some_and(|at| time >= at + ANIMATION_DURATION);
        let mut kept = 0;
        for i in 0..self.len {
            if !gone(&self.dots[i]) {
                self.dots[kept] = self.dots[i];
                kept += 1;
            }
        }
        self.len = kept;
    }

    /// Writes the meter at game `time` in its box with the top-left corner at (0, 0).
    pub fn push(&self, batch: &mut SpriteBatch, scale: f32, time: f64, textures: &MeterTextures) {
        let region = match self.look.square {
            true => textures.white,
            false => textures.disc,
        };
        for dot in &self.dots[..self.len] {
            let age = time - dot.judged.time;
            if age < 0.0 {
                continue;
            }
            // Fades in as it drops into the first row.
            let shown = value_at(
                age.min(ANIMATION_DURATION),
                0.0,
                1.0,
                0.0,
                ANIMATION_DURATION,
                Easing::OutQuint,
            );
            let left = dot.removed.map_or(1.0, |at| {
                let since = (time - at).clamp(0.0, ANIMATION_DURATION);
                value_at(since, 1.0, 0.0, 0.0, ANIMATION_DURATION, Easing::OutQuint)
            });
            let y = dot.row(time) * (SIZE + self.look.spacing) - SIZE * (1.0 - shown);
            let mut sprite = Sprite::new(
                region.texture,
                region.uv,
                [0.0, y * scale],
                [SIZE * scale; 2],
            );
            sprite.colour = Color {
                a: shown * left,
                ..colour_for(dot.judged.result)
            };
            batch.push(&sprite);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(ring: &JudgedRing, count: usize, time: f64) -> ColourErrorView {
        let mut view = ColourErrorView::new(ColourLook {
            count,
            ..ColourLook::default()
        });
        view.update(ring, 0, time);
        view
    }

    #[test]
    fn new_judgements_push_the_old_down_and_out() {
        let mut ring = JudgedRing::default();
        for i in 0..4 {
            ring.push(Judged {
                time: 1000.0 * f64::from(i),
                result: HitResult::Great,
            });
        }
        let settled = view(&ring, 3, 3500.0);
        let rows: Vec<f32> = settled.dots[..settled.len]
            .iter()
            .map(|d| d.row(3500.0))
            .collect();
        assert_eq!(rows, [2.0, 1.0, 0.0]);
        // The fourth from the top fades out below the box.
        let moving = view(&ring, 3, 3050.0);
        assert_eq!((moving.len, moving.dots[0].removed), (4, Some(3000.0)));
        assert!(moving.dots[0].row(3050.0) > 2.0 && moving.dots[0].row(3050.0) < 3.0);
        assert_eq!(settled.size(1.0), [8.0, 28.0]);
    }

    #[test]
    fn it_shows_misses_and_ticks_but_no_bonus() {
        let of = |result| {
            Judged::of(&Judgement {
                object: slam_osu::judgement::ObjectRef {
                    index: 0,
                    nested: None,
                },
                time: 5.0,
                result,
                max_result: result,
                keeps_combo: false,
            })
        };
        assert!(of(HitResult::Miss).is_some() && of(HitResult::LargeTickHit).is_some());
        assert!(of(HitResult::IgnoreHit).is_none() && of(HitResult::SmallBonus).is_none());
    }
}
