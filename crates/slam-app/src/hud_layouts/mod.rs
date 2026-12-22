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

use slam_ui::hud_layout::{self, Builtin, HudLayout, LAYOUT_VERSION, LayoutElement, LayoutError};

use crate::settings::Dirs;

const LAYOUT_FILE: &str = "layout.json";
const SPRITES_DIR: &str = "sprites";
const MAX_ID_LEN: usize = 64;
const MAX_SLUG_LEN: usize = 48;

/// A layout id: `builtin:*` or `[a-z0-9_-]{1,64}`. The latter has no `:` and no separators,
/// so it never collides with a built-in and never leaves the store root.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LayoutId(String);

impl LayoutId {
    pub fn parse(s: &str) -> Option<LayoutId> {
        if Builtin::from_id(s).is_some() {
            return Some(LayoutId(s.to_owned()));
        }
        let ok = !s.is_empty()
            && s.len() <= MAX_ID_LEN
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        ok.then(|| LayoutId(s.to_owned()))
    }

    pub fn is_builtin(&self) -> bool {
        Builtin::from_id(&self.0).is_some()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn builtin(&self) -> Option<Builtin> {
        Builtin::from_id(&self.0)
    }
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
        }
    }

    /// The same store with [`Builtin::Skin`] read from the skin in `skin` (ADR-0252).
    pub fn with_skin(&self, skin: Option<PathBuf>) -> Self {
        Self {
            root: self.root.clone(),
            skin,
            sprites_from: None,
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

    fn dir(&self, id: &LayoutId) -> PathBuf {
        self.root.join(id.as_str())
    }

    fn file(&self, id: &LayoutId) -> PathBuf {
        self.dir(id).join(LAYOUT_FILE)
    }

    /// Builtins first, then user layouts by name (case-insensitive) and id.
    pub fn list(&self) -> Vec<LayoutEntry> {
        let mut out: Vec<LayoutEntry> = Builtin::ALL
            .iter()
            .map(|b| LayoutEntry {
                id: LayoutId(b.id().to_owned()),
                name: b.layout().name,
                builtin: true,
                independent: false,
            })
            .collect();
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
                .is_some_and(|n| n.starts_with(package::IMPORT_PREFIX))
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
                    independent: sprites::independent(&layout.gameplay),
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
        self.create(self.load(id)?, id, new_name)
    }

    /// Makes a new user layout named `new_name` of `layout`, an edited `id`, with the
    /// sprites a copy of `id` takes along.
    pub fn create(&self, mut layout: HudLayout, id: &LayoutId, new_name: &str) -> Result<LayoutId> {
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
        let result = self.fill_copy(id, &dir, &mut layout);
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        result.map(|()| new_id)
    }

    fn fill_copy(&self, from: &LayoutId, dir: &Path, layout: &mut HudLayout) -> Result<()> {
        let own = dir.join(SPRITES_DIR);
        io(&own, std::fs::create_dir(&own))?;
        // The elements' sprite folders (ADR-0196) come along whole.
        if let Some(src) = self.sprites_dir(from) {
            copy_tree(&src, &own)?;
        } else if let Some(skin) = &self.sprites_from {
            sprites::copy(&mut layout.gameplay, skin, &own)?;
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
        let dir = self
            .sprites_dir(id)
            .ok_or_else(|| StoreError::ReadOnly(id.clone()))?;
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
        let to = self
            .sprites_dir(id)
            .ok_or_else(|| StoreError::ReadOnly(id.clone()))?;
        let source = self.sprites_dir(from).map(|dir| dir.join(folder));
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
