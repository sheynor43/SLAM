//! The play's scenes on the draw thread: how one shows, gives way to a new look and goes.

use super::*;

/// When the play's scene came and when it was first shown (ADR-0246).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct SceneReveal {
    pub(super) arrived_ns: u64,
    pub(super) shown_ns: Option<u64>,
}

impl SceneReveal {
    pub(super) fn arrived(now_ns: u64) -> Self {
        Self {
            arrived_ns: now_ns,
            shown_ns: None,
        }
    }

    /// Shows the scene once `loaded`, or once it waited [`SCENE_MAX_WAIT_NS`].
    pub(super) fn settle(&mut self, loaded: bool, now_ns: u64) {
        if self.shown_ns.is_none()
            && (loaded || now_ns.saturating_sub(self.arrived_ns) >= SCENE_MAX_WAIT_NS)
        {
            self.shown_ns = Some(now_ns);
        }
    }

    /// The scene's and the HUD's opacity at `now_ns`: `None` while it loads unseen.
    pub(super) fn alphas(&self, now_ns: u64) -> Option<(f32, f32)> {
        let since = now_ns.saturating_sub(self.shown_ns?);
        let ramp = |length: u64| {
            let t = (since as f64 / length as f64).clamp(0.0, 1.0) as f32;
            t * t * (3.0 - 2.0 * t)
        };
        Some((ramp(SCENE_REVEAL_NS), ramp(HUD_REVEAL_NS)))
    }
}

/// A play's look that a new one took the place of: it goes on being drawn, into a picture
/// that fades over the new look, and is then freed.
pub(super) struct LeavingLook<D: Device> {
    pub(super) id: u64,
    pub(super) scene: PlayScene,
    pub(super) gpu: SceneGpu<D>,
    pub(super) target: D::RenderTarget,
    pub(super) size: Extent,
    pub(super) since_ns: u64,
}

impl<D: Device> LeavingLook<D> {
    /// How opaque it still is at `now_ns`; 0 once it is gone.
    pub(super) fn alpha(&self, now_ns: u64, theme: &Theme) -> f32 {
        let length = theme.transition_ns(LOOK_FADE_NS);
        if length == 0 {
            return 0.0;
        }
        let t = slam_ui::anim::progress(self.since_ns, now_ns, length);
        1.0 - slam_ui::anim::ease_in_out_cubic(t)
    }
}

/// Destroys the leaving look's GPU resources and hands its scene to the loader.
pub(super) fn retire_look<D: Device>(
    look: &mut Option<LeavingLook<D>>,
    trash: &mut Option<SceneTrash>,
    device: &mut D,
) {
    if let Some(look) = look.take() {
        device.destroy_render_target(look.target);
        retire(&mut Some((look.id, look.scene, look.gpu)), trash, device);
    }
}

/// Frees the new look still loading, if any, as [`retire`].
pub(super) fn retire_incoming<D: Device>(
    incoming: &mut Option<(u64, PlayScene, SceneGpu<D>, u64)>,
    trash: &mut Option<SceneTrash>,
    device: &mut D,
) {
    let mut scene = incoming.take().map(|(id, scene, gpu, _)| (id, scene, gpu));
    retire(&mut scene, trash, device);
}

/// Destroys `scene`'s GPU resources and hands it to the loader. Navigation.
pub(super) fn retire<D: Device>(
    scene: &mut Option<(u64, PlayScene, SceneGpu<D>)>,
    trash: &mut Option<SceneTrash>,
    device: &mut D,
) {
    if let Some((_, old, gpu)) = scene.take() {
        gpu.destroy(device);
        if let Some(trash) = trash {
            trash.free(old);
        }
    }
}

/// The miss preview the draw thread holds (ADR-0249): its scene with its GPU resources,
/// the window's snapshots, the picture it draws into and the snapshot it draws.
pub(super) struct HeldPreview<D: Device> {
    pub(super) id: u64,
    pub(super) scene: PlayScene,
    pub(super) gpu: SceneGpu<D>,
    pub(super) frames: crate::miss_preview::PreviewFrames,
    pub(super) target: Option<(D::RenderTarget, Extent)>,
    pub(super) snapshot: Box<slam_play::PlaySnapshot>,
    /// When it came, and whether its images are in: until then (or
    /// [`SCENE_MAX_WAIT_NS`]) the picture stays empty, as a play's scene loads unseen.
    pub(super) arrived_ns: u64,
    pub(super) loaded: bool,
    /// A snapshot has shown it: from then on a snapshot without it means it went. Until
    /// then the snapshot that shows it may still be on its way (it comes a tick after).
    pub(super) shown: bool,
    /// Where it was drawn last (ms from the miss) and how often it went back: each time
    /// counts as a restart, so the cursor's trail starts over (ADR-0249).
    pub(super) last_at: f64,
    pub(super) rewinds: u32,
    /// A frame was drawn into `target`: the picture is this preview's from then on, the
    /// last one's until then.
    pub(super) drawn: bool,
}

/// The last preview's picture, kept while the next one is made (ADR-0249).
pub(super) type StillPicture<D> = Option<(<D as Device>::RenderTarget, Extent)>;

/// Destroys the held preview's GPU resources and hands its scene and snapshots to the
/// loader. Navigation. A drawn picture goes to `still` (whose old one goes) when `keep`.
pub(super) fn retire_preview<D: Device>(
    preview: &mut Option<HeldPreview<D>>,
    still: &mut StillPicture<D>,
    keep: bool,
    trash: &mut Option<SceneTrash>,
    device: &mut D,
) {
    if let Some(held) = preview.take() {
        held.gpu.destroy(device);
        if let Some((target, extent)) = held.target {
            if keep && held.drawn {
                if let Some((old, _)) = still.replace((target, extent)) {
                    device.destroy_render_target(old);
                }
            } else {
                device.destroy_render_target(target);
            }
        }
        if let Some(trash) = trash {
            trash.free(held.scene);
            trash.free_frames(held.frames);
        }
    }
}
