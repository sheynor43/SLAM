//! The store of HUD layouts: built-in presets plus user layouts in `<data>/hud-layouts/`.
//!
//! A user layout is `<root>/<id>/layout.json` with a `sprites/` folder next to it
//! (ADR-0109). Everything here is cold-path file work; the layouts screen (ADR-0195) runs
//! it on its own thread.

pub mod lazer;
pub mod migrate;
pub mod package;
pub mod sprites;
pub mod worker;

use std::fmt;
use std::path::{Path, PathBuf};

use slam_play::hud::{SPRITE_NAME, is_sprite};
use slam_ui::hud_layout::{self, Builtin, HudLayout, LAYOUT_VERSION, LayoutElement, LayoutError};
use slam_ui::results::choice::ResultsChoice;

use crate::settings::Dirs;

const LAYOUT_FILE: &str = "layout.json";
const SPRITES_DIR: &str = "sprites";
/// What starts the name of the folder of the layouts folder, one per process, for the images added to a built-in layout in the editor.
const STAGED_DIR: &str = ".edited-";
const MAX_ID_LEN: usize = 64;
const MAX_SLUG_LEN: usize = 48;

/// A layout id: `builtin:*` or `[a-z0-9_-]{1,64}`. The latter has no `:` and no separators,
/// so it never collides with a built-in and never leaves the store root.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LayoutId(String);

impl LayoutId {
    pub fn parse(s: &str) -> Option<LayoutId> {
        if is_builtin_id(s) {
            return Some(LayoutId(s.to_owned()));
        }
        let ok = !s.is_empty()
            && s.len() <= MAX_ID_LEN
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        ok.then(|| LayoutId(s.to_owned()))
    }

    pub fn is_builtin(&self) -> bool {
        is_builtin_id(&self.0)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn builtin(&self) -> Option<Builtin> {
        Builtin::from_id(&self.0)
    }
}

/// A built-in id of either kind of layout: the HUD's or the results screen's (ADR-0301).
fn is_builtin_id(s: &str) -> bool {
    Builtin::from_id(s).is_some() || ResultsChoice::OFFERED.iter().any(|c| c.id() == s)
}

/// Which section of a layout file a store keeps (ADR-0301): the HUD's `gameplay`, or the
/// results screen's `results`, each in a folder of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Hud,
    Results,
}

impl Section {
    pub fn elements(self, layout: &HudLayout) -> &Vec<LayoutElement> {
        match self {
            Section::Hud => &layout.gameplay,
            Section::Results => &layout.results,
        }
    }

    pub fn elements_mut(self, layout: &mut HudLayout) -> &mut Vec<LayoutElement> {
        match self {
            Section::Hud => &mut layout.gameplay,
            Section::Results => &mut layout.results,
        }
    }
}

/// The built-in results layout `choice` (ADR-0301). Until the skins' own results
/// components are drawn, each starts from the parts of "SLAM".
pub fn results_builtin(choice: ResultsChoice) -> HudLayout {
    let mut layout = HudLayout {
        version: LAYOUT_VERSION,
        name: match choice {
            ResultsChoice::Stable => "stable",
            ResultsChoice::Skin | ResultsChoice::FromStyle => "skin",
            ResultsChoice::Slam => "SLAM",
        }
        .to_owned(),
        gameplay: Vec::new(),
        pause: Vec::new(),
        results: Vec::new(),
        extra: Default::default(),
    };
    layout.results = match choice {
        // stable's look cut into lazer's Legacy components (ADR-0303).
        ResultsChoice::Stable => slam_ui::results::legacy::builtin_stable_section(false),
        _ => slam_ui::results::parts::builtin_section(
            1920.0,
            1080.0,
            &slam_ui::theme::Theme::default(),
        ),
    };
    layout
}

impl fmt::Display for LayoutId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Why a store operation failed.
#[derive(Debug)]
pub enum StoreError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Layout(LayoutError),
    NotFound(LayoutId),
    ReadOnly(LayoutId),
    InvalidId,
    /// Another layout already has the name.
    NameTaken,
    /// A skin's layout could not be written.
    Skin(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Layout(e) => write!(f, "{e}"),
            Self::NotFound(id) => write!(f, "layout `{id}` not found"),
            Self::ReadOnly(id) => write!(f, "layout `{id}` is built in and read-only"),
            Self::InvalidId => write!(f, "invalid layout id"),
            Self::NameTaken => write!(f, "another layout has this name"),
            Self::Skin(e) => write!(f, "the skin's layout: {e}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Layout(e) => Some(e),
            _ => None,
        }
    }
}

impl From<LayoutError> for StoreError {
    fn from(e: LayoutError) -> Self {
        Self::Layout(e)
    }
}

type Result<T> = std::result::Result<T, StoreError>;

fn io<T>(path: &Path, r: std::io::Result<T>) -> Result<T> {
    r.map_err(|source| StoreError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// One row of [`LayoutStore::list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutEntry {
    pub id: LayoutId,
    pub name: String,
    pub builtin: bool,
    /// Its elements draw sprites of its own: it looks the same with any skin.
    pub independent: bool,
}

/// The layouts folder.
#[derive(Debug, Clone)]
pub struct LayoutStore {
    root: PathBuf,
    /// The skin folder [`Builtin::Skin`] reads its layout from.
    skin: Option<PathBuf>,
    /// The skin whose sprites a copy of a built-in layout takes along.
    sprites_from: Option<sprites::SkinRef>,
    section: Section,
}

/// The built-in layout `builtin`; [`Builtin::Skin`] is read from the skin folder `skin`, and
/// is the stable layout when the skin has none that reads (ADR-0252).
fn builtin_layout(builtin: Builtin, skin: Option<&Path>) -> HudLayout {
    (builtin == Builtin::Skin)
        .then(|| lazer::of_skin(skin?))
        .flatten()
        .unwrap_or_else(|| builtin.layout())
}

/// The id for a new layout named `name`: lowercase ASCII alphanumerics, other runs become
/// one `-`, trimmed, at most 48 chars, `layout` when nothing is left.
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(MAX_SLUG_LEN);
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "layout".to_owned()
    } else {
        out.to_owned()
    }
}

impl LayoutStore {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            skin: None,
            sprites_from: None,
            section: Section::Hud,
        }
    }

    /// The store of results layouts in `root` (ADR-0301).
    pub fn results(root: PathBuf) -> Self {
        Self {
            section: Section::Results,
            ..Self::new(root)
        }
    }

    pub fn section(&self) -> Section {
        self.section
    }

    /// The same store with [`Builtin::Skin`] read from the skin in `skin` (ADR-0252).
    pub fn with_skin(&self, skin: Option<PathBuf>) -> Self {
        Self {
            root: self.root.clone(),
            skin,
            sprites_from: None,
            section: self.section,
        }
    }

    /// [`LayoutStore::with_skin`], where a copy or a package of a built-in layout also takes
    /// the skin's sprites along (ADR-0252).
    pub fn with_sprites_of(&self, skin: sprites::SkinRef) -> Self {
        Self {
            sprites_from: Some(skin.clone()),
            ..self.with_skin(skin.dir)
        }
    }

    pub fn in_data_dir(dirs: &Dirs) -> Self {
        Self::new(dirs.hud_layouts())
    }

    /// The results layouts in the data folder (ADR-0301).
    pub fn results_in_data_dir(dirs: &Dirs) -> Self {
        Self::results(dirs.results_layouts())
    }

    fn dir(&self, id: &LayoutId) -> PathBuf {
        self.root.join(id.as_str())
    }

    fn file(&self, id: &LayoutId) -> PathBuf {
        self.dir(id).join(LAYOUT_FILE)
    }

    /// Builtins first, then user layouts by name (case-insensitive) and id.
    pub fn list(&self) -> Vec<LayoutEntry> {
        let mut out: Vec<LayoutEntry> = match self.section {
            Section::Hud => Builtin::ALL
                .iter()
                .map(|b| LayoutEntry {
                    id: LayoutId(b.id().to_owned()),
                    name: b.layout().name,
                    builtin: true,
                    independent: false,
                })
                .collect(),
            Section::Results => ResultsChoice::OFFERED
                .iter()
                .map(|&c| LayoutEntry {
                    id: LayoutId(c.id().to_owned()),
                    name: results_builtin(c).name,
                    builtin: true,
                    independent: false,
                })
                .collect(),
        };
        let Ok(read) = std::fs::read_dir(&self.root) else {
            return out;
        };
        let mut users = Vec::new();
        for entry in read.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let file_name = entry.file_name();
            // An import still unpacking (ADR-0197).
            if file_name
                .to_str()
                .is_some_and(|n| n.starts_with(package::IMPORT_PREFIX) || n.starts_with(STAGED_DIR))
            {
                continue;
            }
            let Some(id) = file_name.to_str().and_then(LayoutId::parse) else {
                tracing::warn!(dir = %entry.path().display(), "skipping layout folder with an invalid id");
                continue;
            };
            if id.is_builtin() {
                tracing::warn!(dir = %entry.path().display(), "skipping layout folder with a built-in id");
                continue;
            }
            match self.read_user(&id) {
                Ok(layout) => users.push(LayoutEntry {
                    id,
                    independent: sprites::independent(self.section.elements(&layout)),
                    name: layout.name,
                    builtin: false,
                }),
                Err(e) => tracing::warn!(%id, "skipping unreadable layout: {e}"),
            }
        }
        users.sort_by_cached_key(|e| (e.name.to_lowercase(), e.id.0.clone()));
        out.extend(users);
        out
    }

    fn read_user(&self, id: &LayoutId) -> Result<HudLayout> {
        let path = self.file(id);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(hud_layout::from_json(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(StoreError::NotFound(id.clone()))
            }
            Err(source) => Err(StoreError::Io { path, source }),
        }
    }

    pub fn load(&self, id: &LayoutId) -> Result<HudLayout> {
        if self.section == Section::Results {
            return match ResultsChoice::from_id(id.as_str()) {
                // "Like lazer": the skin's own `Results.json`, its base's defaults
                // without one (ADR-0301).
                Some(choice @ (ResultsChoice::Skin | ResultsChoice::FromStyle))
                    if id.is_builtin() =>
                {
                    let mut layout = results_builtin(choice);
                    let skin = self.skin.as_deref();
                    layout.results = skin
                        .and_then(lazer::results_of_skin)
                        .unwrap_or_else(|| lazer::results_defaults(skin));
                    Ok(layout)
                }
                Some(choice) if id.is_builtin() => Ok(results_builtin(choice)),
                _ => self.read_user(id),
            };
        }
        match id.builtin() {
            Some(b) => Ok(builtin_layout(b, self.skin.as_deref())),
            None => self.read_user(id),
        }
    }

    pub fn save(&self, id: &LayoutId, layout: &HudLayout) -> Result<()> {
        if id.is_builtin() {
            return Err(StoreError::ReadOnly(id.clone()));
        }
        if !self.dir(id).is_dir() {
            return Err(StoreError::NotFound(id.clone()));
        }
        let mut layout = layout.clone();
        layout.version = LAYOUT_VERSION;
        write_atomic(&self.file(id), hud_layout::to_json(&layout).as_bytes())
    }

    /// Copies any layout, built-in included, into a new user layout named `new_name`.
    pub fn duplicate(&self, id: &LayoutId, new_name: &str) -> Result<LayoutId> {
        self.duplicate_with(id, new_name, None)
    }

    /// As [`duplicate`](Self::duplicate), with `elements` in the store's section in place
    /// of the layout's own.
    pub fn duplicate_with(
        &self,
        id: &LayoutId,
        new_name: &str,
        elements: Option<Vec<LayoutElement>>,
    ) -> Result<LayoutId> {
        let mut layout = self.load(id)?;
        if let Some(elements) = elements {
            *self.section.elements_mut(&mut layout) = elements;
        }
        self.create(layout, id, new_name, &[])
    }

    /// Makes a new user layout named `new_name` of `layout`, an edited `id`, with the
    /// sprites a copy of `id` takes along; of a built-in one the editor's `folders` too.
    pub fn create(
        &self,
        mut layout: HudLayout,
        id: &LayoutId,
        new_name: &str,
        folders: &[String],
    ) -> Result<LayoutId> {
        layout.name = new_name.to_owned();
        layout.version = LAYOUT_VERSION;
        let base = slug(new_name);
        io(&self.root, std::fs::create_dir_all(&self.root))?;
        // `create_dir` is atomic, so the first free id is claimed without a race.
        let (new_id, dir) = (1u32..)
            .find_map(|n| {
                let candidate = if n == 1 {
                    base.clone()
                } else {
                    format!("{base}-{n}")
                };
                let dir = self.root.join(&candidate);
                match std::fs::create_dir(&dir) {
                    Ok(()) => Some(Ok((candidate, dir))),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(source) => Some(Err(StoreError::Io { path: dir, source })),
                }
            })
            .expect("an unbounded range always yields")?;
        let new_id = LayoutId(new_id);
        let result = self.fill_copy(id, &dir, &mut layout, folders);
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        result.map(|()| new_id)
    }

    fn fill_copy(
        &self,
        from: &LayoutId,
        dir: &Path,
        layout: &mut HudLayout,
        folders: &[String],
    ) -> Result<()> {
        let own = dir.join(SPRITES_DIR);
        io(&own, std::fs::create_dir(&own))?;
        // The elements' sprite folders (ADR-0196) come along whole.
        if let Some(src) = self.sprites_dir(from) {
            copy_tree(&src, &own)?;
        } else {
            // The names stay: undo and the clipboard hold them too.
            Self::copy_folders(&self.staged_dir(), &own, folders, false)?;
            for element in self.section.elements_mut(layout) {
                if element
                    .sprite
                    .as_ref()
                    .is_some_and(|f| !own.join(f).is_dir())
                {
                    element.sprite = None;
                }
            }
        }
        if from.is_builtin()
            && let Some(skin) = &self.sprites_from
        {
            sprites::copy(self.section.elements_mut(layout), skin, &own)?;
        }
        write_atomic(
            &dir.join(LAYOUT_FILE),
            hud_layout::to_json(layout).as_bytes(),
        )
    }

    /// Puts the sprites of `skin` that `element` draws in a folder of
    /// layout `id`; its name, `None` when the element draws none.
    pub fn take_sprites(
        &self,
        id: &LayoutId,
        element: &LayoutElement,
        skin: &sprites::SkinRef,
    ) -> Result<Option<String>> {
        // A built-in layout keeps none but its images, until it is saved somewhere.
        if id.is_builtin() && !is_sprite(&element.component) {
            return Ok(None);
        }
        let dir = self.edit_dir(id);
        let mut alone = [LayoutElement {
            sprite: None,
            ..element.clone()
        }];
        sprites::copy(&mut alone, skin, &dir)?;
        let [taken] = alone;
        Ok(taken.sprite)
    }

    /// Copies the sprite folder `folder` of layout `from` into layout `id`; the folder's name
    /// there, or `None` when there is none to copy.
    pub fn copy_sprites(
        &self,
        from: &LayoutId,
        folder: &str,
        id: &LayoutId,
    ) -> Result<Option<String>> {
        let to = self.edit_dir(id);
        let source = Some(self.edit_dir(from).join(folder));
        // A name with a path in it is not one of a layout's folders.
        let plain = Path::new(folder).file_name() == Some(folder.as_ref());
        let Some(source) = source.filter(|dir| {
            // Not through a link: it leads out of the layout.
            plain && std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
        }) else {
            return Ok(None);
        };
        let (name, dir) = sprites::new_folder(&to, folder)?;
        if let Err(e) = copy_tree(&source, &dir) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        Ok(Some(name))
    }

    /// Changes the display name; the id stays.
    pub fn rename(&self, id: &LayoutId, new_name: &str) -> Result<()> {
        if id.is_builtin() {
            return Err(StoreError::ReadOnly(id.clone()));
        }
        let mut layout = self.read_user(id)?;
        if self.name_taken(new_name, Some(id)) {
            return Err(StoreError::NameTaken);
        }
        layout.name = new_name.to_owned();
        self.save(id, &layout)
    }

    /// Whether a layout other than `except` has `name` (ignoring case).
    pub fn name_taken(&self, name: &str, except: Option<&LayoutId>) -> bool {
        let lower = name.to_lowercase();
        self.list()
            .iter()
            .any(|e| Some(&e.id) != except && e.name.to_lowercase() == lower)
    }

    pub fn delete(&self, id: &LayoutId) -> Result<()> {
        if id.is_builtin() {
            return Err(StoreError::ReadOnly(id.clone()));
        }
        let dir = self.dir(id);
        if !dir.is_dir() {
            return Err(StoreError::NotFound(id.clone()));
        }
        io(&dir, std::fs::remove_dir_all(&dir))
    }

    /// Where exported layouts go: `exports` next to the store root, `<data>/exports`
    /// (ADR-0197).
    pub fn exports_dir(&self) -> PathBuf {
        self.root.parent().unwrap_or(&self.root).join("exports")
    }

    /// The sprites folder of a user layout; `None` for built-ins.
    pub fn sprites_dir(&self, id: &LayoutId) -> Option<PathBuf> {
        (!id.is_builtin()).then(|| self.dir(id).join(SPRITES_DIR))
    }
}

impl LayoutStore {
    /// Where the editor keeps the sprite folders of layout `id`: its own, or for a built-in
    /// one a folder of this session, whose images go where the layout is saved.
    pub fn edit_dir(&self, id: &LayoutId) -> PathBuf {
        self.sprites_dir(id).unwrap_or_else(|| self.staged_dir())
    }

    fn staged_dir(&self) -> PathBuf {
        self.root
            .join(format!("{STAGED_DIR}{}", std::process::id()))
    }

    /// Drops what the editor kept for the built-in layouts: this process's, and what a
    /// crashed one left more than a day ago.
    pub fn clear_staged(&self) {
        let _ = std::fs::remove_dir_all(self.staged_dir());
        let Ok(read) = std::fs::read_dir(&self.root) else {
            return;
        };
        for entry in read.flatten() {
            let staged = entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(STAGED_DIR));
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 24 * 3600);
            if staged && old {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }

    /// Copies the sprite folders `names` from `from` into `to` under their names; those not
    /// there are left out, and those there already unless they are to be `replaced`.
    fn copy_folders(from: &Path, to: &Path, names: &[String], replaced: bool) -> Result<()> {
        for name in names {
            let plain = Path::new(name).file_name() == Some(name.as_ref());
            let (source, target) = (from.join(name), to.join(name));
            let there = std::fs::symlink_metadata(&source).is_ok_and(|m| m.is_dir());
            if plain && there && replaced && target.exists() {
                io(&target, std::fs::remove_dir_all(&target))?;
            }
            if plain && there && !target.exists() {
                io(&target, std::fs::create_dir_all(&target))?;
                copy_tree(&source, &target)?;
            }
        }
        Ok(())
    }

    /// The editor goes on from layout `id` with a skin's: the sprite folders `names`, which
    /// undo may bring back, come along.
    pub fn stage(&self, id: &LayoutId, names: &[String]) -> Result<()> {
        match self.sprites_dir(id) {
            // What is there under these names is of a layout edited before.
            Some(own) => Self::copy_folders(&own, &self.staged_dir(), names, true),
            None => Ok(()),
        }
    }

    /// Copies the player's image `file` into a new folder of layout `id`; the folder and the
    /// image's name in it. Fails for a file that is not an image the game reads.
    pub fn add_image(&self, id: &LayoutId, file: &Path) -> Result<(String, String)> {
        let name = file.file_name().and_then(|n| n.to_str());
        let bad = || StoreError::Skin(format!("{}: not an image", file.display()));
        // A GIF moves on the results screen only (ADR-0302).
        let gif = self.section == Section::Results && sprites::is_gif_name(name.unwrap_or(""));
        let name = name
            .filter(|n| gif || sprites::is_image_name(n))
            .ok_or_else(bad)?;
        let bytes = io(file, std::fs::read(file))?;
        if self.section == Section::Results {
            let limits = slam_render::animation::AnimationLimits::default();
            slam_render::animation::decode_animation(&bytes, limits).map_err(|_| bad())?;
        } else {
            let limits = slam_render::image::ImageLimits::default();
            slam_render::image::decode_image(&bytes, limits).map_err(|_| bad())?;
        }
        let (folder, dir) = sprites::image_folder(&self.edit_dir(id))?;
        // Only before the extension is `@2x` the density: elsewhere the lookup drops it.
        let (stem, end) = name.rsplit_once('.').unwrap_or((name, "png"));
        let (stem, density) = match stem.strip_suffix("@2x") {
            Some(stem) => (stem, "@2x"),
            None => (stem, ""),
        };
        let stem = stem.replace("@2x", "");
        let to = dir.join(format!("{stem}{density}.{end}"));
        if let Err(e) = io(&to, std::fs::write(&to, bytes)) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        Ok((folder, format!("{stem}.{end}")))
    }

    /// Puts the images `elements` have in folders of the editor into the skin `skin`, under
    /// names free there, and names them in the elements; the files written.
    fn images_to_skin(
        &self,
        id: &LayoutId,
        elements: &mut [LayoutElement],
        skin: &Path,
    ) -> Result<Vec<PathBuf>> {
        let mut written = Vec::new();
        // A hidden element is not written: its image stays out too.
        for element in elements
            .iter_mut()
            .filter(|e| e.visible && is_sprite(&e.component))
        {
            let Some(folder) = element.sprite.take() else {
                continue;
            };
            let name = element.properties.get(SPRITE_NAME).and_then(|v| v.as_str());
            let name = name.unwrap_or_default().to_owned();
            if let Some(name) =
                sprites::to_skin(&self.edit_dir(id).join(folder), &name, skin, &mut written)?
            {
                element
                    .properties
                    .insert(SPRITE_NAME.to_owned(), name.into());
            }
        }
        Ok(written)
    }
}

/// Copies the files and folders in `from` into the existing folder `to`. Symbolic links
/// are left out, so a link cannot pull in files from outside or loop.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    let Ok(read) = std::fs::read_dir(from) else {
        return Ok(());
    };
    for entry in read.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let target = to.join(entry.file_name());
        if kind.is_file() {
            io(&target, std::fs::copy(entry.path(), &target))?;
        } else if kind.is_dir() {
            io(&target, std::fs::create_dir(&target))?;
            copy_tree(&entry.path(), &target)?;
        }
    }
    Ok(())
}

/// The first of `candidate(None)`, `candidate(Some(2))`, `candidate(Some(3))`, ... that
/// `taken` does not refuse: the name of a copy, numbered only when it has to be.
pub fn unique_copy_name(
    mut candidate: impl FnMut(Option<u32>) -> String,
    taken: impl Fn(&str) -> bool,
) -> String {
    let first = candidate(None);
    if !taken(&first) {
        return first;
    }
    (2u32..)
        .map(|n| candidate(Some(n)))
        .find(|name| !taken(name))
        .expect("an unbounded range always yields")
}

/// Writes through a temp file in the same folder and renames it over `path`.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    io(path, crate::atomic_file::write(path, bytes))
}

#[cfg(test)]
mod tests;
