//! Stable combo milestones, measured from the reference client (ADR-0251).

use std::sync::Arc;

use slam_audio::Sample;
use slam_render::hal::{Blend, Color};
use slam_render::sprite::{Sprite, SpriteBatch};

use crate::circles::SkinSprite;
use crate::hitsounds::{SampleCache, SampleSkins};
use crate::sliders::MAX_ANIMATION_FRAMES;

const BURST_EVENTS: usize = 8;
const STARS_PER_SIDE: usize = 12;
const SLIDE_MS: f32 = 700.0;
const FADE_DELAY_MS: f32 = 200.0;
const FADE_MS: f32 = 1000.0;
const STAR_LIFETIME_MS: f32 = 750.0;

/// Maximum number of sprites this effect adds to a frame, including overlapping stars.
pub const MAX_BURST_SPRITES: usize = 1 + BURST_EVENTS * 2 * STARS_PER_SIDE;

pub fn is_milestone(combo: u32) -> bool {
    matches!(combo, 30 | 60) || (combo >= 100 && combo.is_multiple_of(50))
}

/// A separate, deterministic source of cosmetic randomness.
fn random(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn unit(value: u64) -> f32 {
    (random(value) >> 40) as f32 / (1 << 24) as f32
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Burst {
    time: f64,
    sequence: u32,
    both_sides: bool,
}

impl Burst {
    fn right(self) -> bool {
        random(u64::from(self.sequence)) & 1 != 0
    }

    fn image(self, count: usize, shuffle: bool) -> usize {
        let sequence = u64::from(self.sequence);
        let choice = if shuffle {
            random(sequence ^ 0xdecaf)
        } else {
            sequence
        };
        (choice % count as u64) as usize
    }
}

/// Recent milestones and the attempt's image sequence. Copied in the play snapshot.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ComboBursts {
    events: [Option<Burst>; BURST_EVENTS],
    next: u32,
    latest: Option<Burst>,
}

impl ComboBursts {
    /// Records a change of the combo by one judgement, returning the sequence number
    /// for the milestone's sound. A combo break leaves the sequence alone.
    pub(crate) fn changed(&mut self, old: u32, new: u32, time: f64) -> Option<u32> {
        if new <= old || !is_milestone(new) {
            return None;
        }
        let sequence = self.next;
        let event = Burst {
            time,
            sequence,
            both_sides: new >= 100,
        };
        self.events[sequence as usize % BURST_EVENTS] = Some(event);
        self.latest = Some(event);
        self.next = self.next.wrapping_add(1);
        Some(sequence)
    }

    pub(crate) fn clear_visible(&mut self) {
        self.events.fill(None);
        self.latest = None;
    }

    /// Draw under the HUD. A new burst replaces the last image; stars already in flight
    /// continue independently. All poses are functions of the gameplay clock.
    pub fn push(
        &self,
        batch: &mut SpriteBatch,
        window: [f32; 2],
        time: f64,
        textures: &ComboBurstTextures,
        star: Option<SkinSprite>,
    ) {
        if let Some(event) = self.latest
            && let Some(sprite) = textures.select(event)
            && let Some((slide, alpha)) = pose((time - event.time) as f32)
        {
            let scale = window[1] / 768.0;
            let size = [sprite.size.x * scale, sprite.size.y * scale];
            let right = event.right();
            let x = if right {
                window[0] - size[0] * slide
            } else {
                size[0] * (slide - 1.0)
            };
            let mut uv = sprite.uv;
            if right {
                std::mem::swap(&mut uv.u0, &mut uv.u1);
            }
            let mut image = Sprite::new(sprite.texture, uv, [x, window[1] - size[1]], size);
            image.colour.a = alpha;
            batch.push(&image);
        }
        if let Some(star) = star {
            for event in self.events.iter().flatten() {
                let elapsed = (time - event.time) as f32;
                if !(0.0..STAR_LIFETIME_MS + 100.0).contains(&elapsed) {
                    continue;
                }
                let right = random(u64::from(event.sequence) ^ 0xa2e9) & 1 != 0;
                if event.both_sides || !right {
                    push_stars(batch, window, *event, elapsed, false, star);
                }
                if event.both_sides || right {
                    push_stars(batch, window, *event, elapsed, true, star);
                }
            }
        }
    }
}

fn pose(elapsed: f32) -> Option<(f32, f32)> {
    if !(0.0..FADE_DELAY_MS + FADE_MS).contains(&elapsed) {
        return None;
    }
    let remaining = 1.0 - (elapsed / SLIDE_MS).min(1.0);
    let fade = ((elapsed - FADE_DELAY_MS) / FADE_MS).max(0.0);
    Some((1.0 - remaining * remaining, 1.0 - fade * fade))
}

/// A burst of skinned `star2` particles, approximating the spread seen in stable.
fn push_stars(
    batch: &mut SpriteBatch,
    window: [f32; 2],
    event: Burst,
    elapsed: f32,
    right: bool,
    star: SkinSprite,
) {
    let scale = window[1] / 768.0;
    for i in 0..STARS_PER_SIDE {
        let seed = (u64::from(event.sequence) << 32) | ((right as u64) << 24) | (i as u64 * 8);
        let age = elapsed - unit(seed) * 100.0;
        if !(0.0..STAR_LIFETIME_MS).contains(&age) {
            continue;
        }
        let progress = age / STAR_LIFETIME_MS;
        let distance = (80.0 + unit(seed + 1) * 180.0) * progress * scale;
        let x = if right {
            window[0] - distance
        } else {
            distance
        };
        let y = window[1] * (0.08 + unit(seed + 2) * 0.84)
            + (unit(seed + 3) - 0.5) * 180.0 * progress * scale;
        let size_scale = (0.5 + unit(seed + 4) * 0.8) * scale;
        let size = [star.size.x * size_scale, star.size.y * size_scale];
        let mut sprite = Sprite::new(star.texture, star.uv, [x, y], size);
        sprite.origin = [size[0] * 0.5, size[1] * 0.5];
        sprite.rotation = unit(seed + 5) * std::f32::consts::TAU + progress;
        sprite.colour = Color {
            a: 0.65 * (1.0 - progress),
            ..Color::WHITE
        };
        sprite.blend = Blend::Additive;
        batch.push(&sprite);
    }
}

/// Resolved image alternatives, with the same fixed budget as other skin frame sets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComboBurstTextures {
    sprites: [Option<SkinSprite>; MAX_ANIMATION_FRAMES],
    len: usize,
    shuffle: bool,
}

impl Default for ComboBurstTextures {
    fn default() -> Self {
        Self {
            sprites: [None; MAX_ANIMATION_FRAMES],
            len: 0,
            shuffle: false,
        }
    }
}

impl ComboBurstTextures {
    pub(crate) fn new(
        sprites: impl IntoIterator<Item = Option<SkinSprite>>,
        shuffle: bool,
    ) -> Self {
        let mut result = Self {
            shuffle,
            ..Self::default()
        };
        for (slot, sprite) in result.sprites.iter_mut().zip(sprites) {
            *slot = sprite;
            result.len += 1;
        }
        result
    }

    fn select(&self, event: Burst) -> Option<SkinSprite> {
        if self.len == 0 {
            return None;
        }
        self.sprites[event.image(self.len, self.shuffle)]
    }
}

/// Predecoded sounds and custom combo counts, owned by [`crate::GameplaySounds`].
#[derive(Debug, Default)]
pub struct ComboBurstSamples {
    enabled: bool,
    fallback: Option<Arc<Sample>>,
    numbered: Vec<Arc<Sample>>,
    custom: Option<Vec<(u32, Arc<Sample>)>>,
}

impl ComboBurstSamples {
    /// Resolve once on the preparation thread, following the profile and beatmap sample layers.
    pub fn load(skins: SampleSkins<'_>, cache: &mut SampleCache, enabled: bool) -> Self {
        if !enabled {
            return Self::default();
        }
        // A numbered set and its custom counts belong to the same audio provider.
        // Beatmap hitsounds are gated independently of beatmap images.
        for (_, skin, _) in skins.sources("Gameplay/comboburst") {
            let mut sample = |name: &str| skin.sample(name).and_then(|path| cache.get(&path));
            if let Some(values) = skin.setting("CustomComboBurstSounds") {
                let combos: Vec<_> = values
                    .split(',')
                    .enumerate()
                    .filter_map(|(index, value)| {
                        let combo = value.trim().parse::<u32>().ok()?;
                        (combo > 0).then_some((index, combo))
                    })
                    .collect();
                if !combos.is_empty() {
                    let custom = combos
                        .into_iter()
                        .filter_map(|(index, combo)| {
                            Some((combo, sample(&format!("Gameplay/comboburst-{index}"))?))
                        })
                        .collect();
                    return Self {
                        enabled,
                        custom: Some(custom),
                        ..Self::default()
                    };
                }
            }
            let mut numbered = Vec::new();
            while let Some(sound) = sample(&format!("Gameplay/comboburst-{}", numbered.len())) {
                numbered.push(sound);
            }
            let fallback = sample("Gameplay/comboburst");
            if !numbered.is_empty() || fallback.is_some() {
                return Self {
                    enabled,
                    fallback,
                    numbered,
                    custom: None,
                };
            }
        }
        Self {
            enabled,
            ..Self::default()
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn sample(&self, combo: u32, sequence: Option<u32>) -> Option<&Arc<Sample>> {
        if let Some(custom) = &self.custom {
            return custom
                .iter()
                .find(|(count, _)| *count == combo)
                .map(|(_, sample)| sample);
        }
        let sequence = sequence?;
        if self.numbered.is_empty() {
            self.fallback.as_ref()
        } else {
            self.numbered.get(sequence as usize % self.numbered.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slam_osu::Vec2;
    use slam_render::{atlas::UvRect, textures::TextureId};

    slam_testkit::install_counting_allocator!();

    #[test]
    fn milestones_repeat_but_the_image_sequence_survives_a_break() {
        let mut bursts = ComboBursts::default();
        for (index, combo) in [30, 60, 30, 60, 100, 150, 200].into_iter().enumerate() {
            assert_eq!(
                bursts.changed(combo - 1, combo, index as f64),
                Some(index as u32)
            );
            assert_eq!(bursts.latest.unwrap().image(3, false), index % 3);
            assert_eq!(bursts.changed(combo, 0, index as f64), None);
        }
        for combo in [0, 29, 31, 59, 61, 90, 99, 101, 149, 151] {
            assert!(!is_milestone(combo));
        }
    }

    #[test]
    fn measured_slide_and_fade_are_independent() {
        assert_eq!(pose(0.0), Some((0.0, 1.0)));
        assert_eq!(pose(200.0).unwrap().1, 1.0);
        assert_eq!(pose(350.0).unwrap().0, 0.75);
        assert_eq!(pose(700.0), Some((1.0, 0.75)));
        assert_eq!(pose(1200.0), None);
        assert_eq!(pose(-1.0), None);
    }

    #[test]
    fn random_side_and_image_are_repeatable_and_vary() {
        let events: Vec<_> = (0..32)
            .map(|sequence| Burst {
                time: 0.0,
                sequence,
                both_sides: false,
            })
            .collect();
        assert!(events.iter().any(|e| e.right()));
        assert!(events.iter().any(|e| !e.right()));
        assert!(events.windows(2).any(|e| e[0].right() == e[1].right()));
        assert!(events.iter().any(|e| e.image(3, true) != e.image(3, false)));
        assert!(events.iter().all(|e| e.image(3, true) < 3));
    }

    #[test]
    fn sprite_is_bottom_aligned_mirrored_on_the_right_and_draws_without_allocations() {
        let sprite = SkinSprite {
            texture: TextureId(1),
            uv: UvRect {
                u0: 0.1,
                v0: 0.2,
                u1: 0.7,
                v1: 0.8,
            },
            size: Vec2::new(256.0, 256.0),
        };
        let textures = ComboBurstTextures::new([Some(sprite)], false);
        let mut batch = SpriteBatch::with_capacity(MAX_BURST_SPRITES);
        let mut bursts = ComboBursts::default();
        slam_testkit::assert_no_alloc(|| {
            for index in 0..32 {
                let time = f64::from(index) * 10.0;
                bursts.changed(99, 100, time);
                batch.clear();
                bursts.push(
                    &mut batch,
                    [1920.0, 1080.0],
                    time + 700.0,
                    &textures,
                    Some(sprite),
                );
                let right = bursts.latest.unwrap().right();
                let vertices = batch.vertices();
                assert_eq!(
                    vertices[0].position,
                    [if right { 1560.0 } else { 0.0 }, 720.0]
                );
                assert_eq!(
                    vertices[2].position,
                    [if right { 1920.0 } else { 360.0 }, 1080.0]
                );
                assert_eq!(
                    vertices[0].uv[0],
                    if right { sprite.uv.u1 } else { sprite.uv.u0 }
                );
                assert_eq!(vertices[0].colour[3], 0.75);
                assert!(batch.len() <= MAX_BURST_SPRITES);
            }
        });
    }
}
