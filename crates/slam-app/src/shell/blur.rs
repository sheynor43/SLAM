//! Blurred backgrounds: the screens', the toolbar's glass and what is around the play.

use super::*;

/// A background blurred into a render target, and which image at which window size.
pub(super) struct BlurSlot<D: Device> {
    pub(super) blur: Blur<D>,
    pub(super) image: Option<slam_render::upload::TextureHandle>,
    pub(super) window: Extent,
    /// The blur's width the image was blurred with.
    pub(super) radius: f32,
}

/// What a blur is of: the image, the window and the blur's width. One that failed is not
/// tried again until one of them changes.
pub(super) type BlurKey = (slam_render::upload::TextureHandle, Extent, f32);

pub(super) fn blurred_region<D: Device>(
    region: AtlasRegion,
    image: slam_render::upload::TextureHandle,
    slots: &[BlurSlot<D>; 2],
    ids: [TextureId; 2],
    window: Extent,
    radius: f32,
) -> AtlasRegion {
    let slot = slots.iter().position(|slot| {
        radius > 0.0 && slot.image == Some(image) && slot.window == window && slot.radius == radius
    });
    slot.map_or(region, |slot| AtlasRegion {
        texture: ids[slot],
        uv: slam_render::atlas::UvRect::FULL,
        ..region
    })
}

pub(super) fn toolbar_glass_height(
    theme: &Theme,
    toolbar: &slam_ui::toolbar::ToolbarFrame,
    height: f32,
    glass_mix: f32,
) -> u32 {
    if toolbar.visible && toolbar.slide > 0.0 && toolbar.transparency > 0.0 && glass_mix > 0.0 {
        let (away, _) = toolbar.slide_pose();
        (theme.toolbar_height * theme.scale(height) * (1.0 - away))
            .round()
            .clamp(0.0, height) as u32
    } else {
        0
    }
}

/// Writes what is around a scaled picture (ADR-0261) over a window of `window` pixels, in
/// units that make the window `units` big: black, and the beatmap's blurred background
/// over it when the settings ask. Allocation-free once `shapes` has room.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_around<D: Device>(
    shapes: &mut ShapeBatch,
    backgrounds: &mut Option<(TextureUploads, BackgroundFade)>,
    snapshot: &ShellSnapshot,
    r: &Resources<D>,
    window: Extent,
    units: Extent,
    radius: f32,
    now_ns: u64,
) {
    let (w, h) = (units.width as f32, units.height as f32);
    shapes.push_shape(&slam_render::shape::Shape::new(
        r.white.texture,
        r.white.uv,
        [0.0, 0.0],
        [w, h],
        Color::BLACK,
    ));
    if !snapshot.scaling.background {
        return;
    }
    let Some((uploads, fade)) = backgrounds else {
        return;
    };
    let from = shapes.len();
    let dim = fade.dim();
    fade.set_dim(snapshot.scaling.dim);
    let (width, height) = (window.width as f32, window.height as f32);
    fade.push(shapes, width, height, now_ns, 1.0, 1.0, |h| {
        match uploads.get(h) {
            TextureState::Ready(region) => Some(blurred_region(
                region,
                h,
                &r.loader_blurs,
                LOADER_BLUR_TEXTURES,
                units,
                radius,
            )),
            _ => None,
        }
    });
    fade.set_dim(dim);
    let map = Affine {
        a: w / width.max(1.0),
        d: h / height.max(1.0),
        ..Affine::IDENTITY
    };
    shapes.transform_from(from, &map, [1.0; 4]);
}

/// Blurs the background images `wanted` that are not blurred at the `window`'s size yet
/// (ADR-0123), at a quarter of the window, `blur` window pixels wide. Draws into render
/// targets only when an image or the size changes; then targets the window again.
#[allow(clippy::too_many_arguments)]
pub(super) fn blur_backgrounds<D: Device>(
    device: &mut D,
    textures: &Textures<D::Texture>,
    slots: &mut [BlurSlot<D>; 2],
    failed: &mut Option<BlurKey>,
    uploads: &TextureUploads,
    wanted: [Option<slam_render::upload::TextureHandle>; 2],
    window: Extent,
    blur: f32,
) {
    let mut drew = false;
    let max_side = device.limits().max_texture_size;
    for image in wanted.into_iter().flatten() {
        if slots
            .iter()
            .any(|s| s.image == Some(image) && s.window == window && s.radius == blur)
            || *failed == Some((image, window, blur))
        {
            continue;
        }
        let TextureState::Ready(region) = uploads.get(image) else {
            continue;
        };
        let Some(texture) = textures.get(region.texture) else {
            continue;
        };
        // Its own slot at another size, or one showing nothing wanted.
        let index = slots
            .iter()
            .position(|s| s.image == Some(image))
            .or_else(|| {
                slots
                    .iter()
                    .position(|s| s.image.is_none_or(|old| !wanted.contains(&Some(old))))
            });
        let Some(slot) = index.and_then(|i| slots.get_mut(i)) else {
            continue;
        };
        let height = (window.height / 4).clamp(1, max_side);
        let scale = height as f32 / region.size.height.max(1) as f32;
        let width = ((region.size.width as f32 * scale).round() as u32).clamp(1, max_side);
        drew = true;
        slot.image = None;
        if slot
            .blur
            .run(
                device,
                texture,
                region.uv,
                Extent::new(width, height),
                blur / 4.0,
            )
            .is_ok()
        {
            slot.image = Some(image);
            slot.window = window;
            slot.radius = blur;
        } else {
            *failed = Some((image, window, blur));
        }
    }
    if drew {
        device.begin_pass(None, None);
    }
}
