//! A new language or a new look of the menus coming in smoothly (ADR-0271): the frame as it
//! was stays over the new one and fades out.
//!
//! The update thread asks for a picture ([`LookChange`]) and changes nothing until the draw
//! thread has taken it; the picture then hides the views being laid out again, and fades once
//! they are on show.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use slam_render::shape::{Shape, ShapeBatch};
use slam_render::textures::TextureId;
use slam_render::{Color, Device, Extent, RenderTargetDesc, TextureFormat};
use slam_ui::theme::{Animations, ColourScheme, Theme};

use crate::settings::Settings;

/// The textures the two pictures are drawn as: one taken while another fades has it in it.
pub(super) const STILL_TEXTURES: [TextureId; 2] =
    [TextureId(u32::MAX - 11), TextureId(u32::MAX - 12)];

/// How long the picture fades, ms at speed 1.
const FADE_MS: f32 = 280.0;
/// The picture waits no longer than this for the new views.
const HOLD_NS: u64 = 600_000_000;
/// The update thread waits no longer than this for the picture: a window that is not drawn
/// takes none.
const WAIT_NS: u64 = 80_000_000;

/// What of the settings changes the whole look at a pick: not what a slider moves through.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    language: Option<String>,
    scheme: ColourScheme,
    animations: Animations,
    effects: bool,
    shadows: bool,
    blur: bool,
}

impl Look {
    fn is_of(&self, settings: &Settings) -> bool {
        let general = &settings.general;
        self.language == general.language
            && self.scheme == general.colour_scheme
            && self.animations == general.animations
            && self.effects == general.effects
            && self.shadows == general.shadows
            && self.blur == general.blur
    }

    fn of(settings: &Settings) -> Look {
        let general = &settings.general;
        Look {
            language: general.language.clone(),
            scheme: general.colour_scheme,
            animations: general.animations,
            effects: general.effects,
            shadows: general.shadows,
            blur: general.blur,
        }
    }
}

/// The update thread's side: holds a change back until the picture is taken.
pub(super) struct LookChange {
    applied: Look,
    /// Pictures asked for, in the snapshot.
    asked: u64,
    taken: Arc<AtomicU64>,
    /// When the change waiting goes on without one.
    until_ns: Option<u64>,
}

impl LookChange {
    pub(super) fn new(settings: &Settings, taken: Arc<AtomicU64>) -> LookChange {
        LookChange {
            applied: Look::of(settings),
            asked: 0,
            taken,
            until_ns: None,
        }
    }

    /// The picture wanted now, 0 for none: one nobody took in time is wanted no more.
    pub(super) fn asked(&self) -> u64 {
        self.until_ns.map_or(0, |_| self.asked)
    }

    /// Whether `settings`' look may be put in force at `now_ns`. `fades`: a picture is wanted
    /// where the player is. Allocates on a change only, a pick of the player's.
    pub(super) fn ready(&mut self, settings: &Settings, fades: bool, now_ns: u64) -> bool {
        if self.applied.is_of(settings) {
            // Picked and taken back meanwhile too.
            self.until_ns = None;
            return true;
        }
        if fades && settings.general.animations != Animations::Off {
            let until = *self.until_ns.get_or_insert_with(|| {
                self.asked += 1;
                now_ns.saturating_add(WAIT_NS)
            });
            if self.taken.load(Ordering::Acquire) < self.asked && now_ns < until {
                return false;
            }
        }
        self.until_ns = None;
        self.applied = Look::of(settings);
        true
    }
}

/// The draw thread's side: the pictures.
pub(super) struct LookFade<D: Device> {
    targets: [Option<(D::RenderTarget, Extent)>; 2],
    /// Which of them is over the frame.
    current: usize,
    /// The pictures asked for that were taken.
    seen: u64,
    taken: Arc<AtomicU64>,
    /// When it was taken and of which switch of the views.
    held: Option<(u64, u64)>,
    /// When it began to fade.
    fading_ns: Option<u64>,
    /// This frame goes into `current`'s picture.
    taking: bool,
    /// How opaque the other picture was as this one is taken: it is in it.
    under: Option<f32>,
}

impl<D: Device> LookFade<D> {
    pub(super) fn new(taken: Arc<AtomicU64>) -> LookFade<D> {
        LookFade {
            targets: [None, None],
            current: 0,
            seen: 0,
            taken,
            held: None,
            fading_ns: None,
            taking: false,
            under: None,
        }
    }

    /// Whether a picture is over the frame, the one being taken included.
    pub(super) fn shows(&self) -> bool {
        self.held.is_some() || self.fading_ns.is_some()
    }

    /// Follows a frame of `size` pixels: takes a picture when `asked` is new and `can` (the
    /// menus over the whole window), lets the one there go once `shown`, the switch of the
    /// views on show, has caught up with `wanted`. A new picture is a texture made anew: a
    /// pick of the player's, not every frame.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn follow(
        &mut self,
        device: &mut D,
        asked: u64,
        can: bool,
        size: Extent,
        wanted: u64,
        shown: u64,
        now_ns: u64,
        theme: &Theme,
    ) {
        self.taking = false;
        self.under = None;
        if asked > self.seen {
            self.seen = asked;
            let next = 1 - self.current;
            let under = self.shows().then(|| self.alpha(now_ns, theme));
            if can && self.make(device, next, size) {
                self.under = under;
                self.current = next;
                self.held = Some((now_ns, wanted));
                self.fading_ns = None;
                self.taking = true;
                // Told once it is drawn, see `took`.
                return;
            }
            self.taken.store(asked, Ordering::Release);
        }
        if let Some((since, switch)) = self.held {
            let there = wanted > switch && shown == wanted;
            if there || now_ns.saturating_sub(since) >= HOLD_NS {
                self.held = None;
                self.fading_ns = Some(now_ns);
            }
        }
        let gone = self
            .fading_ns
            .is_some_and(|since| Self::alpha_at(since, now_ns, theme) <= 0.0);
        // Another size of the window: the picture does not fit any more.
        let unfit = self.targets[self.current]
            .as_ref()
            .is_some_and(|(_, extent)| *extent != size);
        if gone || (unfit && self.shows()) || !can {
            self.held = None;
            self.fading_ns = None;
        }
        if !self.shows() {
            self.free(device);
        } else if let Some((old, _)) = self.targets[1 - self.current].take() {
            // It is in the one there is now.
            device.destroy_render_target(old);
        }
    }

    fn make(&mut self, device: &mut D, slot: usize, size: Extent) -> bool {
        if let Some((old, _)) = self.targets[slot].take() {
            device.destroy_render_target(old);
        }
        let made = device.create_render_target(&RenderTargetDesc {
            size,
            format: TextureFormat::Rgba8,
        });
        match made {
            Ok(target) => {
                self.targets[slot] = Some((target, size));
                true
            }
            Err(e) => {
                tracing::warn!("look: no picture of the screen: {e}");
                false
            }
        }
    }

    pub(super) fn free(&mut self, device: &mut D) {
        for slot in &mut self.targets {
            if let Some((target, _)) = slot.take() {
                device.destroy_render_target(target);
            }
        }
    }

    fn alpha_at(since_ns: u64, now_ns: u64, theme: &Theme) -> f32 {
        let length = theme.transition_ns(Theme::ns(FADE_MS));
        1.0 - slam_ui::anim::ease_in_out_cubic(slam_ui::anim::progress(since_ns, now_ns, length))
    }

    fn alpha(&self, now_ns: u64, theme: &Theme) -> f32 {
        match self.fading_ns {
            Some(since) => Self::alpha_at(since, now_ns, theme),
            None => 1.0,
        }
    }

    /// Puts the picture over what is in `shapes`; returns its place there, after the place of
    /// the one that was fading as this one is taken (the same without one): that goes into
    /// the new picture, over all else.
    pub(super) fn push(
        &self,
        shapes: &mut ShapeBatch,
        size: Extent,
        now_ns: u64,
        theme: &Theme,
    ) -> Option<(u32, u32)> {
        if !self.shows() {
            return None;
        }
        let first = shapes.len() as u32;
        if let Some(alpha) = self.under {
            self.push_slot(shapes, 1 - self.current, size, alpha);
        }
        let at = shapes.len() as u32;
        self.push_slot(shapes, self.current, size, self.alpha(now_ns, theme));
        Some((first, at))
    }

    fn push_slot(&self, shapes: &mut ShapeBatch, slot: usize, size: Extent, alpha: f32) {
        shapes.push_shape(&Shape::new(
            STILL_TEXTURES[slot],
            slam_render::atlas::UvRect::FULL,
            [0.0, 0.0],
            [size.width as f32, size.height as f32],
            Color {
                a: alpha,
                ..Color::WHITE
            },
        ));
    }

    /// The target this frame goes to, when it is a picture.
    pub(super) fn target(&self) -> Option<&D::RenderTarget> {
        let (target, _) = self.targets[self.current].as_ref()?;
        self.taking.then_some(target)
    }

    /// The pictures' textures, as [`STILL_TEXTURES`].
    pub(super) fn pictures(&self, device: &D) -> [Option<&D::Texture>; 2] {
        [0, 1].map(|slot: usize| {
            let (target, _) = self.targets[slot].as_ref()?;
            Some(device.render_target_texture(target))
        })
    }

    /// The picture is drawn: the update thread may change the look.
    pub(super) fn took(&self) {
        self.taken.store(self.seen, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn with(change: impl FnOnce(&mut Settings)) -> Settings {
        let mut settings = Settings::default();
        change(&mut settings);
        settings
    }

    #[test]
    fn a_new_look_waits_for_the_picture_and_not_for_ever() {
        let taken = Arc::new(AtomicU64::new(0));
        let mut change = LookChange::new(&Settings::default(), Arc::clone(&taken));
        assert!(change.ready(&Settings::default(), true, 0));
        assert_eq!(change.asked(), 0);

        let russian = with(|s| s.general.language = Some("ru".into()));
        assert!(!change.ready(&russian, true, 0));
        assert!(!change.ready(&russian, true, MS));
        assert_eq!(change.asked(), 1, "one picture for a change");
        taken.store(1, Ordering::Release);
        assert!(change.ready(&russian, true, 2 * MS));
        assert_eq!(change.asked(), 0);

        let nord = with(|s| s.general.colour_scheme = ColourScheme::Nord);
        assert!(!change.ready(&nord, true, 3 * MS));
        assert!(change.ready(&nord, true, 3 * MS + WAIT_NS), "nobody draws");
        assert_eq!(change.asked(), 0, "nor later");
        assert!(change.ready(&nord, true, 4 * MS));
    }

    #[test]
    fn in_a_play_without_animations_or_for_a_slider_it_is_at_once() {
        let taken = Arc::new(AtomicU64::new(0));
        let mut change = LookChange::new(&Settings::default(), taken);
        assert!(change.ready(
            &with(|s| s.general.colour_scheme = ColourScheme::Nord),
            false,
            0
        ));
        let still = with(|s| {
            s.general.colour_scheme = ColourScheme::Blue;
            s.general.animations = Animations::Off;
        });
        assert!(change.ready(&still, true, 0));
        let mut dragged = still.clone();
        dragged.general.menu_scale = 1.4;
        dragged.general.shadow_strength = 0.3;
        dragged.general.toolbar_height = 60.0;
        assert!(change.ready(&dragged, true, 0));
        assert_eq!(change.asked(), 0);
    }
}
