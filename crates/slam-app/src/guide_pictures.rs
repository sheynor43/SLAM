//! The pictures of the welcome window's guide (ADR-0269): the game's own screens in the
//! player's language, in the binary. Loaded when a page that shows them opens and let go with
//! the window; the drawing threads never wait for them.
//!
//! A screen the guide comes closer to has a second picture, as large as the screen it was
//! taken from: the small one alone would be blurred there, the large one jagged as a whole.

use std::io;

use slam_render::atlas::AtlasRegion;
use slam_render::textures::Textures;
use slam_render::upload::{
    ReleaseError, TextureHandle, TextureKind, TextureLoaderConfig, TextureRequests, TextureState,
    TextureUploads, texture_loader,
};
use slam_render::{Device, Limits};
use slam_ui::welcome::Scene;

// The handle for each scene must occupy the same slot in every language.
macro_rules! pictures {
    ($language:literal) => {
        pictures!($language: "menu", "songs", "game", "options", "skins", "pins",
            "builder", "hud", "presets", "sounds", "menu-close", "songs-close", "game-close",
            "options-close", "skins-close")
    };
    ($language:literal: $($name:literal),*) => {
        &[$(($name, include_bytes!(concat!(
            "../../../assets/guide/", $language, "/", $name, ".jpg"
        )))),*]
    };
}

type Files = &'static [(&'static str, &'static [u8])];

const ENGLISH: Files = pictures!("en");
const RUSSIAN: Files = pictures!("ru");
const SIMPLIFIED_CHINESE: Files = pictures!("zh-CN");
/// What the names of the pictures to see from near end with.
const CLOSE: &str = "-close";
/// How many files a language has.
const FILES: usize = ENGLISH.len();

/// The pictures asked for, by their place among the files.
pub type Handles = [Option<TextureHandle>; FILES];

fn files(language: &str) -> Files {
    if language.eq_ignore_ascii_case("zh-CN") {
        SIMPLIFIED_CHINESE
    } else if language.starts_with("ru") {
        RUSSIAN
    } else {
        ENGLISH
    }
}

/// `scene`'s picture among `handles`, the one to see from near when `close`.
pub fn picture_of(handles: &Handles, scene: Scene, close: bool) -> Option<TextureHandle> {
    let file = scene.file();
    let at = ENGLISH.iter().position(|(name, _)| {
        if close {
            name.strip_suffix(CLOSE) == Some(file)
        } else {
            *name == file
        }
    })?;
    handles[at]
}

/// The update thread's side.
pub struct PictureLink {
    requests: TextureRequests,
    shown: Handles,
    /// Handles the full queue would not take back yet.
    owed: Vec<TextureHandle>,
    language: String,
}

impl PictureLink {
    /// Asks for the pictures in `language`, those that are not there. Allocates: a page opens.
    pub fn show(&mut self, language: &str) -> Handles {
        if self.language != language {
            self.hide();
            self.language = language.to_owned();
        }
        self.settle();
        // What is still to be let go has the places first.
        if self.owed.is_empty() {
            for (handle, (name, bytes)) in self.shown.iter_mut().zip(files(language)) {
                if handle.is_none() {
                    *handle = self
                        .requests
                        .load(bytes.to_vec(), TextureKind::Standalone)
                        .inspect_err(|e| tracing::warn!("guide: {name}: {e}"))
                        .ok();
                }
            }
        }
        self.shown
    }

    /// Lets the pictures go; what a full queue does not take goes with the next call.
    pub fn hide(&mut self) {
        self.owed
            .extend(self.shown.iter_mut().filter_map(Option::take));
        self.settle();
    }

    fn settle(&mut self) {
        let requests = &mut self.requests;
        self.owed
            .retain(|handle| matches!(requests.release(*handle), Err(ReleaseError::QueueFull)));
    }
}

/// Starts the loader for a device with `limits`.
pub fn spawn(limits: Limits) -> io::Result<(PictureLink, TextureUploads)> {
    let config = TextureLoaderConfig {
        // The outgoing set and its replacement can coexist during a language change.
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
        owed: Vec::new(),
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

    pub fn region(&self, handles: &Handles, scene: Scene, close: bool) -> Option<AtlasRegion> {
        let handle = picture_of(handles, scene, close)?;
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
        for tag in ["en", "ru", "zh-CN"] {
            let files = files(tag);
            for scene in Scene::ALL {
                let size = |file: String| {
                    let (_, bytes) = files.iter().find(|(name, _)| *name == file)?;
                    let limits = slam_render::image::ImageLimits {
                        max_side: 4096,
                        max_bytes: 64 << 20,
                    };
                    let image = slam_render::image::decode_image(bytes, limits).unwrap();
                    Some((image.size.width, image.size.height))
                };
                assert_eq!(size(scene.file().into()), Some((960, 540)), "{scene:?}");
                // Those the guide comes closer to.
                if !scene.places().is_empty() {
                    let close = size(format!("{}{CLOSE}", scene.file()));
                    assert_eq!(close, Some((1920, 1080)), "{scene:?}");
                }
            }
        }
    }

    #[test]
    fn changing_language_replaces_the_handles_including_the_close_ups() {
        let (mut link, _uploads) = spawn(Limits {
            max_texture_size: 4096,
            max_uniform_block_size: 16384,
            max_uniform_buffer_slots: 16,
            max_texture_slots: 16,
        })
        .unwrap();
        let before = link.show("ru");
        let after = link.show("zh-CN");
        assert_eq!(link.show("zh-CN"), after);
        for scene in Scene::ALL {
            for close in [false, true] {
                let handle = picture_of(&after, scene, close);
                // Practice shares both pictures with Play, even though it has no places.
                let expected = !close || scene == Scene::Practice || !scene.places().is_empty();
                assert_eq!(handle.is_some(), expected, "{scene:?} close={close}");
                if let Some(handle) = handle {
                    assert_ne!(picture_of(&before, scene, close).unwrap(), handle);
                }
            }
        }
        for close in [false, true] {
            assert_eq!(
                picture_of(&after, Scene::Play, close),
                picture_of(&after, Scene::Practice, close)
            );
        }
        link.hide();
        assert!(link.shown.iter().all(Option::is_none));
    }

    #[test]
    fn the_guide_uses_the_selected_language_and_falls_back_to_english() {
        for (tag, expected) in [
            ("en", ENGLISH),
            ("ru", RUSSIAN),
            ("ru-RU", RUSSIAN),
            ("zh-CN", SIMPLIFIED_CHINESE),
            ("zh-cn", SIMPLIFIED_CHINESE),
            ("zh-TW", ENGLISH),
            ("fr", ENGLISH),
        ] {
            assert!(files(tag) == expected, "{tag}");
        }
    }
}
