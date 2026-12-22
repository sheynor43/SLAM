//! The skin builder's disk side (ADR-0193): profiles are listed, created, renamed, deleted
//! and edited, and the previews of an element are read, on the `slam-skin-builder` thread.
//!
//! Like the results screen's images (ADR-0158) there are three ends: the update thread's
//! [`BuilderLink`] sends requests and takes the state that comes back; the thread does the
//! file work and queues the previews on its own texture loader; the draw thread's
//! [`BuilderTextures`] uploads them and resolves them for the screen.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::thread::Thread;
use std::time::Duration;

use slam_render::hal::Device;
use slam_render::textures::Textures;
use slam_render::upload::{
    TextureHandle, TextureKind, TextureLoaderConfig, TextureRequests, TextureState, TextureUploads,
    texture_loader,
};
use slam_skin::profile::{ElementSource, SkinProfile};
use slam_skin::registry::{self, ElementDef};
use slam_skin::{AnimationOptions, Skin, SkinChain, SkinSource};
use slam_ui::widgets::DropdownView;

use crate::menu_cursor::{CursorShown, SkinImage, reached};
use crate::skin_profiles;

/// Previews the loader holds at most: the shown one and the candidate, each with one more
/// on its way out, and the small pictures of the lists, twice as they change.
pub const MAX_BUILDER_TEXTURES: u32 = 8 + 2 * MAX_THUMBS as u32;

/// The most small pictures at once.
pub const MAX_THUMBS: usize = 48;
/// The most pixels of a side of one.
const THUMB_SIDE: u32 = 128;

const RING: usize = 128;
const PARK: Duration = Duration::from_millis(100);

/// What a small picture is of: `element` from `source` (`None` the base skin), as the open
/// profile was at `epoch`.
#[derive(Clone, Debug, PartialEq)]
pub struct ThumbKey {
    pub element: &'static str,
    pub source: Option<ElementSource>,
    pub epoch: u32,
}

/// What the update thread asks for. Each carries what it needs, so the thread keeps no
/// state the update thread does not know about besides its skin cache.
#[derive(Debug)]
pub enum Request {
    /// Lists the profiles and skins and opens `selected`.
    Open {
        profiles_dir: PathBuf,
        /// The songs folder: `Skins` is next to it (ADR-0051).
        songs: Option<PathBuf>,
        /// The skin whose presets are listed (ADR-0194); `None` the default skin.
        skin: Option<String>,
        selected: Option<String>,
    },
    /// Lists the presets of another skin, for the settings' profile row (ADR-0194).
    ListFor {
        profiles_dir: PathBuf,
        skin: Option<String>,
    },
    /// Saves the open preset as a skin folder in `Skins` (ADR-0194).
    SaveAsSkin,
    /// Opens another profile.
    Select(String),
    /// Creates a profile `"{stem} N"` over `base` and opens it.
    New { stem: String, base: Option<String> },
    /// Renames the open profile.
    Rename(String),
    /// Deletes the open profile.
    Delete,
    /// Sets the source of an element of the open profile; `None` is the base skin.
    SetSource {
        element: &'static str,
        source: Option<ElementSource>,
    },
    /// Copies a dropped file into the open profile as a file of `element`.
    AddFile {
        element: &'static str,
        path: PathBuf,
    },
    /// The element shown: its "now" preview and whether it has own files.
    Show(&'static str),
    /// The source under the cursor: `None` none, `Some(None)` the base skin.
    Candidate {
        element: &'static str,
        source: Option<Option<ElementSource>>,
    },
    /// Small pictures; each is answered by a [`Reply::Thumb`].
    Thumbs(Vec<ThumbKey>),
    /// The screen left: the skin cache goes.
    Close,
    /// A preview the draw thread no longer shows.
    Release(TextureHandle),
}

/// A preview as the thread found it.
#[derive(Clone, Debug, PartialEq)]
pub enum Preview {
    /// The element has no file in its source (nor in the default skin).
    None,
    /// An image, queued on the loader.
    Image(SkinImage),
    /// A sample element: the file to play.
    Sample(PathBuf),
}

impl Preview {
    fn handle(&self) -> Option<TextureHandle> {
        match self {
            Preview::Image(image) => Some(image.handle),
            _ => None,
        }
    }
}

/// Why a request failed, for the screen to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The new name is taken or not a valid file name.
    NameTaken,
    /// Anything else; the log has the reason.
    Disk,
}

/// What the thread answers: the whole state after a request, or just a preview.
#[derive(Debug)]
pub enum Reply {
    State(Box<BuilderState>),
    /// The presets of the skin [`Request::ListFor`] asked about.
    Profiles(Arc<[String]>),
    /// The folder the preset was saved as; `None` when saving failed.
    Saved(Option<String>),
    Now(Preview),
    Candidate(Preview),
    /// A small picture, and the files its source itself has for the element.
    Thumb(Box<(ThumbKey, Preview, Arc<str>)>),
    Failed(Failure),
}

/// The builder's state on disk after a request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuilderState {
    /// The profiles, sorted as [`skin_profiles::list`] sorts them.
    pub profiles: Arc<[String]>,
    /// The skins in `Skins`.
    pub skins: Arc<[String]>,
    /// The open profile and its contents; `None` when there is none.
    pub open: Option<(String, SkinProfile)>,
    /// Whether the shown element has files in the open profile's folder.
    pub files_available: bool,
}

impl BuilderState {
    /// The index of the open profile in [`profiles`](Self::profiles).
    pub fn selected(&self) -> Option<usize> {
        let (name, _) = self.open.as_ref()?;
        self.profiles.iter().position(|p| p == name)
    }
}

// ---- Previews ----

/// The file that previews `element` in `chain`: its first image as the element's own view
/// finds it (the first frame of an animation, `@2x` first), else its first sample.
pub fn preview_file(chain: &SkinChain, element: &ElementDef) -> Option<PreviewFile> {
    let view = chain.element(element.id);
    for texture in element.textures {
        let name = match texture.glyphs {
            Some(_) => {
                let prefixes = view.skin(SkinSource::User).font_prefixes();
                texture.expand(&prefixes).into_iter().next()?
            }
            None => texture.name.to_owned(),
        };
        let found = match texture.animation {
            Some(separator) => view
                .animation(
                    &name,
                    AnimationOptions {
                        animatable: true,
                        separator,
                        ..AnimationOptions::default()
                    },
                )
                .and_then(|a| a.value.frames.into_iter().next()),
            None => view.texture(&name).map(|t| t.value),
        };
        if let Some(file) = found {
            return Some(PreviewFile::Image(file.path, file.scale));
        }
    }
    element
        .samples
        .iter()
        .find_map(|sample| view.sample(sample.name))
        .map(|found| PreviewFile::Sample(found.value))
}

/// A preview's file.
#[derive(Clone, Debug, PartialEq)]
pub enum PreviewFile {
    /// An image and its density.
    Image(PathBuf, f32),
    Sample(PathBuf),
}

// ---- Thread ----

/// Builds the settings' profile row dropdown for a list of profile names (ADR-0193).
pub type ProfileDropdown = Box<dyn Fn(&[String]) -> DropdownView + Send>;

/// The draw thread's end of the profile row's dropdowns: the newest replaces the shown one.
pub struct ProfileViews {
    views: rtrb::Consumer<DropdownView>,
    old: rtrb::Producer<DropdownView>,
}

impl ProfileViews {
    /// The newest dropdown, if one arrived. Does not allocate.
    pub fn take(&mut self) -> Option<DropdownView> {
        let mut latest = None;
        while let Ok(view) = self.views.pop() {
            if let Some(older) = latest.replace(view) {
                self.give_back(older);
            }
        }
        latest
    }

    /// Hands a replaced dropdown back to the thread to free; with the ring full it is freed
    /// here.
    pub fn give_back(&mut self, view: DropdownView) {
        let _ = self.old.push(view);
    }
}

/// The thread's end of the dropdowns.
struct Dropdowns {
    build: ProfileDropdown,
    views: rtrb::Producer<DropdownView>,
    old: rtrb::Consumer<DropdownView>,
    /// The list the last dropdown was built for.
    built: Arc<[String]>,
}

impl Dropdowns {
    /// Sends a dropdown for `profiles` if the list changed; frees the returned ones.
    fn follow(&mut self, profiles: &Arc<[String]>) {
        while self.old.pop().is_ok() {}
        if *self.built == **profiles {
            return;
        }
        self.built = Arc::clone(profiles);
        // A full ring loses it: the settings keep the older list until the next change.
        let _ = self.views.push((self.build)(profiles));
    }
}

/// The thread's own state: the skins it loaded, kept while the screen is open.
struct Worker {
    profiles_dir: PathBuf,
    skins_root: Option<PathBuf>,
    default: Option<Skin>,
    skins: HashMap<String, Option<Skin>>,
    files: Option<Option<Skin>>,
    state: BuilderState,
    shown: Option<&'static str>,
    /// The skin whose presets are listed (ADR-0194).
    skin: Option<String>,
}

impl Worker {
    fn new() -> Self {
        Worker {
            profiles_dir: PathBuf::new(),
            skins_root: None,
            default: None,
            skins: HashMap::new(),
            files: None,
            state: BuilderState::default(),
            shown: None,
            skin: None,
        }
    }

    fn default_skin(&mut self) -> Option<Skin> {
        if self.default.is_none() {
            self.default = crate::default_skin::dir()
                .and_then(|dir| Skin::load_default(dir).map_err(|e| e.to_string()))
                .inspect_err(|e| tracing::warn!("skin builder: {e}"))
                .ok();
        }
        self.default.clone()
    }

    fn skin(&mut self, name: &str) -> Option<Skin> {
        let root = self.skins_root.as_ref()?;
        self.skins
            .entry(name.to_owned())
            .or_insert_with(|| {
                Skin::load(root.join(name))
                    .inspect_err(|e| tracing::warn!("skin builder: skin {name}: {e}"))
                    .ok()
            })
            .clone()
    }

    fn files_skin(&mut self) -> Option<Skin> {
        let (name, _) = self.state.open.as_ref()?;
        let dir = skin_profiles::files_dir(&skin_profiles::profile_file(&self.profiles_dir, name));
        self.files
            .get_or_insert_with(|| Skin::load(dir).ok())
            .clone()
    }

    /// The skin of `source`: `None` outer when it cannot be loaded (the element then
    /// comes from the base), `Some(None)` the default skin.
    fn source_skin(&mut self, source: &ElementSource) -> Option<Option<Skin>> {
        match source {
            ElementSource::Default => Some(None),
            ElementSource::Files => self.files_skin().map(Some),
            ElementSource::Skin(name) => self.skin(name).map(Some),
        }
    }

    /// The chain the open profile makes, with `element` taken from `source` (`Some(None)`:
    /// the base) instead of the profile's own source.
    fn chain(
        &mut self,
        element: &'static str,
        source: Option<Option<ElementSource>>,
    ) -> Option<SkinChain> {
        let default = self.default_skin()?;
        let (_, profile) = self.state.open.clone()?;
        let base = profile.base.as_deref().and_then(|name| self.skin(name));
        let mut chain = SkinChain::new(base, default);
        let source = match source {
            Some(source) => source,
            None => profile.source(element).cloned(),
        };
        if let Some(source) = source
            && let Some(skin) = self.source_skin(&source)
        {
            chain.set_override(element, skin);
        }
        Some(chain)
    }

    fn preview(
        &mut self,
        requests: &mut TextureRequests,
        element: &'static str,
        source: Option<Option<ElementSource>>,
    ) -> Preview {
        let Some(def) = registry::element(element) else {
            return Preview::None;
        };
        let Some(chain) = self.chain(element, source) else {
            return Preview::None;
        };
        match preview_file(&chain, def) {
            Some(PreviewFile::Image(path, scale)) => {
                read_image(requests, &path, scale).map_or(Preview::None, Preview::Image)
            }
            Some(PreviewFile::Sample(path)) => Preview::Sample(path),
            None => Preview::None,
        }
    }

    /// The small picture of `key` and the source's own files for it.
    fn thumb(&mut self, requests: &mut TextureRequests, key: &ThumbKey) -> (Preview, Arc<str>) {
        let nothing = || (Preview::None, Arc::from(""));
        let Some(def) = registry::element(key.element) else {
            return nothing();
        };
        let mut files = String::new();
        if let Some(source) = &key.source {
            let skin = match self.source_skin(source) {
                Some(None) => self.default_skin(),
                Some(skin) => skin,
                None => None,
            };
            files = skin.map_or_else(String::new, |skin| own_files(&skin, def));
            if files.is_empty() {
                return nothing();
            }
        }
        let Some(chain) = self.chain(key.element, Some(key.source.clone())) else {
            return nothing();
        };
        let preview = match preview_file(&chain, def) {
            Some(PreviewFile::Image(path, scale)) => {
                small_image(requests, &path, scale).map_or(Preview::None, Preview::Image)
            }
            Some(PreviewFile::Sample(path)) => Preview::Sample(path),
            None => Preview::None,
        };
        (preview, files.into())
    }

    fn files_available(&self) -> bool {
        match (&self.state.open, self.shown.and_then(registry::element)) {
            (Some((name, _)), Some(def)) => {
                skin_profiles::has_own_files(&self.profiles_dir, name, def)
            }
            _ => false,
        }
    }

    /// Lists the presets of the skin again and opens `name` (none if it is gone).
    fn reopen(&mut self, name: Option<&str>) {
        self.state.profiles =
            skin_profiles::list_for(&self.profiles_dir, self.skin.as_deref()).into();
        self.files = None;
        self.state.open = name.and_then(|name| {
            let file = skin_profiles::profile_file(&self.profiles_dir, name);
            let (profile, warnings) = SkinProfile::load(&file)
                .inspect_err(|e| tracing::warn!("skin builder: {}: {e}", file.display()))
                .ok()?;
            for warning in warnings {
                tracing::warn!("skin builder: {}: {warning}", file.display());
            }
            Some((name.to_owned(), profile))
        });
        self.state.files_available = self.files_available();
    }

    fn save(&mut self) -> Result<(), Failure> {
        let Some((name, profile)) = &self.state.open else {
            return Ok(());
        };
        let file = skin_profiles::profile_file(&self.profiles_dir, name);
        profile.save(&file).map_err(|e| {
            tracing::warn!("skin builder: {}: {e}", file.display());
            Failure::Disk
        })
    }

    /// Carries out `request`; `Some` with the reply to send.
    fn handle(&mut self, requests: &mut TextureRequests, request: Request) -> Option<Reply> {
        let open_name = || self.state.open.as_ref().map(|(n, _)| n.clone());
        let failed = |e: std::io::Error| {
            tracing::warn!("skin builder: {e}");
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                Reply::Failed(Failure::NameTaken)
            } else {
                Reply::Failed(Failure::Disk)
            }
        };
        match request {
            Request::Open {
                profiles_dir,
                songs,
                skin,
                selected,
            } => {
                self.profiles_dir = profiles_dir;
                self.skin = skin;
                self.state.skins = songs
                    .as_deref()
                    .map(crate::settings::skins::skin_dirs)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(name, _)| name)
                    .collect::<Vec<_>>()
                    .into();
                self.skins_root = songs
                    .as_deref()
                    .and_then(crate::settings::skins::skins_root);
                self.reopen(selected.as_deref());
            }
            Request::Select(name) => self.reopen(Some(&name)),
            Request::ListFor { profiles_dir, skin } => {
                self.profiles_dir = profiles_dir;
                self.skin = skin;
                self.state.profiles =
                    skin_profiles::list_for(&self.profiles_dir, self.skin.as_deref()).into();
                return Some(Reply::Profiles(Arc::clone(&self.state.profiles)));
            }
            Request::SaveAsSkin => {
                let (name, profile) = self.state.open.clone()?;
                let file = skin_profiles::profile_file(&self.profiles_dir, &name);
                let saved = match (&self.skins_root, crate::default_skin::dir()) {
                    (Some(root), Ok(default_dir)) => crate::skin_export::export(
                        &profile,
                        &name,
                        &crate::skin_export::ExportDirs {
                            skins_root: root,
                            files_dir: &skin_profiles::files_dir(&file),
                            default_dir: &default_dir,
                        },
                    )
                    .inspect_err(|e| tracing::warn!("skin builder: save as skin: {e}"))
                    .ok(),
                    _ => None,
                };
                if saved.is_some() {
                    // The new folder is a skin like the others now.
                    self.skins.clear();
                }
                return Some(Reply::Saved(saved));
            }
            Request::New { stem, base } => {
                match skin_profiles::create(&self.profiles_dir, &stem, base.as_deref()) {
                    Ok(name) => self.reopen(Some(&name)),
                    Err(e) => return Some(failed(e)),
                }
            }
            Request::Rename(to) => {
                let from = open_name()?;
                if !skin_profiles::is_profile_name(&to) {
                    return Some(Reply::Failed(Failure::NameTaken));
                }
                if let Err(e) = skin_profiles::rename(&self.profiles_dir, &from, &to) {
                    return Some(failed(e));
                }
                self.reopen(Some(&to));
            }
            Request::Delete => {
                let name = open_name()?;
                if let Err(e) = skin_profiles::delete(&self.profiles_dir, &name) {
                    return Some(failed(e));
                }
                self.reopen(None);
            }
            Request::SetSource { element, source } => {
                let (_, profile) = self.state.open.as_mut()?;
                profile.set_source(element, source);
                if let Err(failure) = self.save() {
                    return Some(Reply::Failed(failure));
                }
            }
            Request::AddFile { element, path } => {
                let name = open_name()?;
                let def = registry::element(element)?;
                match skin_profiles::add_own_file(&self.profiles_dir, &name, def, &path) {
                    Ok(Some(_)) => {
                        self.reopen(Some(&name));
                    }
                    Ok(None) => return None,
                    Err(e) => {
                        tracing::warn!("skin builder: {}: {e}", path.display());
                        return Some(Reply::Failed(Failure::Disk));
                    }
                }
            }
            Request::Show(element) => {
                self.shown = Some(element);
                self.state.files_available = self.files_available();
                let preview = self.preview(requests, element, None);
                return Some(Reply::Now(preview));
            }
            Request::Candidate { element, source } => {
                let preview = match source {
                    Some(source) => self.preview(requests, element, Some(source)),
                    None => Preview::None,
                };
                return Some(Reply::Candidate(preview));
            }
            // Answered one by one in [`run`].
            Request::Thumbs(_) => return None,
            Request::Close => {
                self.skins.clear();
                self.files = None;
                self.shown = None;
                return None;
            }
            Request::Release(handle) => {
                // A full queue loses the release: the texture stays until the exit.
                let _ = requests.release(handle);
                return None;
            }
        }
        Some(Reply::State(Box::new(self.state.clone())))
    }
}

/// The most file names told of an element.
const MAX_FILES: usize = 4;

/// The names of the files `skin` itself has for `element`, and whether any is `@2x`.
fn own_files(skin: &Skin, element: &ElementDef) -> String {
    let mut names: Vec<String> = Vec::new();
    let mut dense = false;
    for texture in element.textures {
        let name = match texture.glyphs {
            Some(_) => match texture.expand(&skin.font_prefixes()).into_iter().next() {
                Some(name) => name,
                None => continue,
            },
            None => texture.name.to_owned(),
        };
        let options = AnimationOptions {
            animatable: texture.animation.is_some(),
            separator: texture.animation.unwrap_or(""),
            ..AnimationOptions::default()
        };
        let first = skin
            .animation(&name, options)
            .and_then(|a| a.frames.into_iter().next());
        if let Some(file) = first {
            dense |= file.scale == 2.0;
            names.push(name);
        }
    }
    for sample in element.samples {
        if skin.sample(sample.name).is_some() {
            names.push(sample.name.to_owned());
        }
    }
    let more = names.len().saturating_sub(MAX_FILES);
    names.truncate(MAX_FILES);
    let mut text = names.join(", ");
    if more > 0 {
        text.push_str(&format!(" +{more}"));
    }
    if dense {
        text.push_str(" · @2x");
    }
    text
}

/// The image at `path` made small enough for a list.
fn small_image(requests: &mut TextureRequests, path: &Path, scale: f32) -> Option<SkinImage> {
    let bytes = std::fs::read(path).ok()?;
    let limits = slam_render::image::ImageLimits::default();
    let image = slam_render::image::decode_image(&bytes, limits).ok()?;
    let (w, h) = (image.size.width, image.size.height);
    let most = w.max(h).max(1);
    let (image, scale) = if most > THUMB_SIDE {
        let side = |v: u32| (v * THUMB_SIDE / most).max(1);
        let small = crate::thumbnails::make::downscale(&image, (0, 0, w, h), side(w), side(h));
        (small, 1.0)
    } else {
        (image, scale)
    };
    let handle = requests
        .load_pixels(image, TextureKind::Standalone)
        .inspect_err(|e| tracing::warn!("skin builder: {}: {}", path.display(), e.reason))
        .ok()?;
    Some(SkinImage { handle, scale })
}

fn read_image(requests: &mut TextureRequests, path: &Path, scale: f32) -> Option<SkinImage> {
    let bytes = std::fs::read(path)
        .inspect_err(|e| tracing::warn!("skin builder: {}: {e}", path.display()))
        .ok()?;
    let handle = requests
        .load(bytes, TextureKind::Standalone)
        .inspect_err(|e| tracing::warn!("skin builder: {}: {}", path.display(), e.reason))
        .ok()?;
    Some(SkinImage { handle, scale })
}

fn run(
    mut requests: TextureRequests,
    mut commands: rtrb::Consumer<Request>,
    mut replies: rtrb::Producer<Reply>,
    mut dropdowns: Dropdowns,
) {
    let mut worker = Worker::new();
    loop {
        while let Ok(request) = commands.pop() {
            if let Request::Thumbs(keys) = request {
                for key in keys {
                    let (preview, files) = worker.thumb(&mut requests, &key);
                    let handle = preview.handle();
                    let reply = Reply::Thumb(Box::new((key, preview, files)));
                    if replies.push(reply).is_err()
                        && let Some(handle) = handle
                    {
                        let _ = requests.release(handle);
                    }
                }
                continue;
            }
            let reply = worker.handle(&mut requests, request);
            dropdowns.follow(&worker.state.profiles);
            let Some(reply) = reply else {
                continue;
            };
            if let Err(rtrb::PushError::Full(reply)) = replies.push(reply) {
                let handle = match &reply {
                    Reply::Now(p) | Reply::Candidate(p) => p.handle(),
                    _ => None,
                };
                if let Some(handle) = handle {
                    let _ = requests.release(handle);
                }
            }
        }
        if commands.is_abandoned() {
            return;
        }
        std::thread::park_timeout(PARK);
    }
}

/// Starts the `slam-skin-builder` thread and returns the update thread's end, the draw
/// thread's uploads and acknowledgement, and the thread's handle (it ends once the link is
/// dropped).
pub fn spawn(
    config: &TextureLoaderConfig,
    profiles: Arc<[String]>,
    dropdown: ProfileDropdown,
) -> std::io::Result<(
    BuilderLink,
    TextureUploads,
    CursorShown,
    ProfileViews,
    std::thread::JoinHandle<()>,
)> {
    let config = TextureLoaderConfig {
        max_textures: MAX_BUILDER_TEXTURES,
        request_capacity: MAX_BUILDER_TEXTURES as usize,
        job_capacity: 2,
        ..*config
    };
    let (requests, uploads) = texture_loader(&config)?;
    let (commands, commands_rx) = rtrb::RingBuffer::new(RING);
    let (replies_tx, replies) = rtrb::RingBuffer::new(RING);
    let (views_tx, views) = rtrb::RingBuffer::new(4);
    let (old, old_rx) = rtrb::RingBuffer::new(8);
    let dropdowns = Dropdowns {
        build: dropdown,
        views: views_tx,
        old: old_rx,
        built: profiles,
    };
    let thread = std::thread::Builder::new()
        .name("slam-skin-builder".into())
        .spawn(move || run(requests, commands_rx, replies_tx, dropdowns))?;
    let shown = CursorShown::default();
    Ok((
        BuilderLink {
            commands: Some(commands),
            replies: Some(replies),
            thread: Some(thread.thread().clone()),
            shown: shown.share(),
            seq: 0,
            retiring: Vec::with_capacity(MAX_BUILDER_TEXTURES as usize),
        },
        uploads,
        shown,
        ProfileViews { views, old },
        thread,
    ))
}

// ---- Update thread ----

/// The update thread's end. Sending a request allocates only what the request carries
/// (names and paths, on the player's actions); the per-tick work does not allocate.
///
/// A preview the screen stopped showing is released only after the draw thread
/// acknowledged a later snapshot (ADR-0066), as for the results screen's images.
pub struct BuilderLink {
    commands: Option<rtrb::Producer<Request>>,
    replies: Option<rtrb::Consumer<Reply>>,
    thread: Option<Thread>,
    shown: Arc<AtomicU32>,
    seq: u32,
    /// Previews to release once the draw thread has drawn past `.1`.
    retiring: Vec<(TextureHandle, u32)>,
}

impl BuilderLink {
    /// A link without a thread: requests go nowhere (tests, or the thread failed to start).
    pub fn none() -> Self {
        BuilderLink {
            commands: None,
            replies: None,
            thread: None,
            shown: Arc::default(),
            seq: 0,
            retiring: Vec::new(),
        }
    }

    /// Sends `request`; a full queue drops it (with a log line).
    pub fn send(&mut self, request: Request) {
        let Some(commands) = &mut self.commands else {
            return;
        };
        if commands.push(request).is_err() {
            tracing::warn!("skin builder: request queue full");
        }
        if let Some(thread) = &self.thread {
            thread.unpark();
        }
    }

    /// The next reply, if any.
    pub fn poll(&mut self) -> Option<Reply> {
        self.replies.as_mut()?.pop().ok()
    }

    /// Lets go of `preview`'s texture once the draw thread has drawn a snapshot without it.
    pub fn retire(&mut self, preview: &Preview) {
        if let Some(handle) = preview.handle()
            && self.retiring.len() < self.retiring.capacity()
        {
            self.retiring.push((handle, self.seq));
        }
    }

    /// Advances the snapshot count and releases what the draw thread no longer shows.
    /// Returns the `seq` the tick's snapshot carries.
    pub fn tick(&mut self) -> u32 {
        self.seq = self.seq.wrapping_add(1);
        let shown = self.shown.load(std::sync::atomic::Ordering::Acquire);
        let mut i = 0;
        while i < self.retiring.len() {
            let (handle, after) = self.retiring[i];
            if reached(shown, after.wrapping_add(1)) {
                self.retiring.swap_remove(i);
                self.send(Request::Release(handle));
            } else {
                i += 1;
            }
        }
        self.seq
    }
}

// ---- Draw thread ----

/// The draw thread's end: the previews' uploaded textures.
pub struct BuilderTextures {
    uploads: Option<TextureUploads>,
    shown: Option<CursorShown>,
}

impl BuilderTextures {
    /// `uploads` of [`spawn`]; without them no image previews show.
    pub fn new(uploads: Option<TextureUploads>, shown: Option<CursorShown>) -> Self {
        BuilderTextures { uploads, shown }
    }

    /// Uploads the images that came in; once per frame before drawing.
    pub fn process<D: Device>(&mut self, device: &mut D, textures: &mut Textures<D::Texture>) {
        if let Some(uploads) = &mut self.uploads {
            uploads.process(device, textures);
        }
    }

    /// Acknowledges the snapshot `seq`.
    pub fn acknowledge(&self, seq: u32) {
        if let Some(shown) = &self.shown {
            shown.set(seq);
        }
    }

    /// The state of `image`'s texture.
    pub fn get(&self, image: SkinImage) -> Option<TextureState> {
        Some(self.uploads.as_ref()?.get(image.handle))
    }
}

#[cfg(test)]
mod tests;
