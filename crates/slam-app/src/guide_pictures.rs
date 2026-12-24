//! The pictures of the welcome window's guide (ADR-0269): the game's own screens in the
//! player's language, in the binary. Loaded when a page that shows them opens and let go with
//! the window; the drawing threads never wait for them.

use std::io;

use slam_render::atlas::AtlasRegion;
use slam_render::textures::Textures;
use slam_render::upload::{
    TextureHandle, TextureKind, TextureLoaderConfig, TextureRequests, TextureState, TextureUploads,
    texture_loader,
};
use slam_render::{Device, Limits};
use slam_ui::welcome::Scene;

macro_rules! pictures {
    ($language:literal: $($name:literal),*) => {
        &[$(($name, include_bytes!(concat!(
            "../../../assets/guide/", $language, "/", $name, ".jpg"
        )))),*]
    };
}

type Files = &'static [(&'static str, &'static [u8])];

const ENGLISH: Files = pictures!("en": "menu", "songs", "game", "options", "skins", "pins",
    "builder", "hud", "presets", "sounds");
const RUSSIAN: Files = pictures!("ru": "menu", "songs", "game", "options", "skins", "pins",
    "builder", "hud", "presets", "sounds");
/// How many files a language has.
const FILES: usize = ENGLISH.len();
const _: () = assert!(RUSSIAN.len() == FILES);

/// The pictures asked for, by their place among the files.
pub type Handles = [Option<TextureHandle>; FILES];

fn files(language: &str) -> Files {
    if language.starts_with("ru") {
        RUSSIAN
    } else {
        ENGLISH
    }
}

/// `scene`'s picture among `handles`.
pub fn picture_of(handles: &Handles, scene: Scene) -> Option<TextureHandle> {
    let at = ENGLISH.iter().position(|(name, _)| *name == scene.file())?;
    handles[at]
}

/// The update thread's side.
pub struct PictureLink {
    requests: TextureRequests,
    shown: Handles,
    language: String,
}

impl PictureLink {
    /// Asks for the pictures in `language`, if they are not there. Allocates: a page opens.
    pub fn show(&mut self, language: &str) -> Handles {
        if self.language != language || self.shown.iter().all(Option::is_none) {
            self.hide();
            self.language = language.to_owned();
            for (handle, (name, bytes)) in self.shown.iter_mut().zip(files(language)) {
                *handle = self
                    .requests
                    .load(bytes.to_vec(), TextureKind::Standalone)
                    .inspect_err(|e| tracing::warn!("guide: {name}: {e}"))
                    .ok();
            }
        }
        self.shown
    }

    /// Lets the pictures go. A full queue keeps the rest for the next time.
    pub fn hide(&mut self) {
        for handle in &mut self.shown {
            if handle.is_some_and(|handle| self.requests.release(handle).is_ok()) {
                *handle = None;
            }
        }
    }
}

/// Starts the loader for a device with `limits`.
pub fn spawn(limits: Limits) -> io::Result<(PictureLink, TextureUploads)> {
    let config = TextureLoaderConfig {
        // Two languages, while one takes the other's place.
        max_textures: 2 * FILES as u32,
        max_pages: 1,
        request_capacity: 4 * FILES,
        job_capacity: 2,
        ..TextureLoaderConfig::new(limits)
    };
    let (requests, uploads) = texture_loader(&config)?;
    let link = PictureLink {
        requests,
        shown: [None; FILES],
        language: String::new(),
    };
    Ok((link, uploads))
}

/// The draw thread's side.
pub struct PictureView(Option<TextureUploads>);

impl PictureView {
    pub fn new(uploads: Option<TextureUploads>) -> PictureView {
        PictureView(uploads)
    }

    /// Uploads what came in; once a frame.
    pub fn process<D: Device>(&mut self, device: &mut D, textures: &mut Textures<D::Texture>) {
        if let Some(uploads) = &mut self.0 {
            uploads.process(device, textures);
        }
    }

    pub fn region(&self, handles: &Handles, scene: Scene) -> Option<AtlasRegion> {
        let handle = picture_of(handles, scene)?;
        match self.0.as_ref()?.get(handle) {
            TextureState::Ready(region) => Some(region),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_has_its_picture_in_every_language() {
        for files in [ENGLISH, RUSSIAN] {
            for scene in Scene::ALL {
                let (_, bytes) = files
                    .iter()
                    .find(|(name, _)| *name == scene.file())
                    .unwrap_or_else(|| panic!("{scene:?}"));
                let limits = slam_render::image::ImageLimits {
                    max_side: 4096,
                    max_bytes: 64 << 20,
                };
                let image = slam_render::image::decode_image(bytes, limits).unwrap();
                assert_eq!((image.size.width, image.size.height), (1280, 720));
            }
        }
        let names = |files: Files| files.iter().map(|(name, _)| *name).collect::<Vec<_>>();
        assert_eq!(names(ENGLISH), names(RUSSIAN));
    }
}
