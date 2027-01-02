//! The shell, installer and previews share a small atlas for shapes and language flags.

use slam_render::atlas::{Atlas, AtlasError, AtlasRegion};
use slam_render::image::{ImageLimits, decode_png};
use slam_render::textures::Textures;
use slam_render::{Device, Extent, TextureFormat};
use slam_ui::welcome::Flags;

// flag-icons v7.10.0, flags/4x3/*.svg rendered at 112 px with resvg (THIRD_PARTY_NOTICES).
const GB: &[u8] = include_bytes!("../../../assets/flag-icons/gb.png");
const RU: &[u8] = include_bytes!("../../../assets/flag-icons/ru.png");
const CN: &[u8] = include_bytes!("../../../assets/flag-icons/cn.png");

pub(crate) fn upload<D: Device>(
    device: &mut D,
    textures: &mut Textures<D::Texture>,
) -> Result<(AtlasRegion, Flags), AtlasError> {
    let mut atlas = Atlas::new(Extent::new(256, 256), TextureFormat::Rgba8);
    let white = atlas.add(device, textures, Extent::new(8, 8), &[255; 8 * 8 * 4])?;
    let mut flag = |name: &str, bytes: &[u8]| {
        let image = decode_png(bytes, ImageLimits::default())
            .map_err(|e| tracing::error!("flag {name}: {e}"))
            .ok()?;
        atlas
            .add(device, textures, image.size, &image.pixels)
            .map_err(|e| tracing::error!("flag {name}: {e}"))
            .ok()
    };
    let flags = Flags {
        gb: flag("gb", GB),
        ru: flag("ru", RU),
        cn: flag("cn", CN),
    };
    Ok((white, flags))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_three_flags_share_the_white_texture_at_four_by_three() {
        let mut device = slam_render::fake_device::Fake::default();
        let mut textures = Textures::new();
        let (white, flags) = upload(&mut device, &mut textures).unwrap();
        for region in [flags.gb, flags.ru, flags.cn] {
            let flag = region.expect("built-in flag");
            assert_eq!(flag.size, Extent::new(112, 84));
            assert_eq!(flag.texture, white.texture);
        }
    }
}
