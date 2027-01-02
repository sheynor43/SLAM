//! `.slamhud` files (ADR-0197): a layout's `layout.json` and `sprites/` in one zip.
//!
//! Export packs any layout, built-in included; import unpacks an untrusted file into a new
//! user layout. Cold-path file work: the layouts thread exports, the import thread imports.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufReader, Cursor};
use std::path::{Path, PathBuf};

use slam_formats::archive::{ArchiveError, ArchiveReader, ArchiveWriter};
use slam_ui::hud_layout::{self, LAYOUT_VERSION, LayoutError};

use super::{LAYOUT_FILE, LayoutId, LayoutStore, SPRITES_DIR, StoreError, unique_copy_name};

/// The file extension, without the dot.
pub const EXTENSION: &str = "slamhud";
/// The extension of a results layout's file (ADR-0305), without the dot.
pub const RESULTS_EXTENSION: &str = "slamresults";

/// The extension of a file of `section`'s layouts.
pub fn extension(section: super::Section) -> &'static str {
    match section {
        super::Section::Hud => EXTENSION,
        super::Section::Results => RESULTS_EXTENSION,
    }
}
/// The largest `.slamhud` file imported.
pub const MAX_PACKAGE_BYTES: u64 = 64 << 20;
/// The most files in one `.slamhud`.
pub const MAX_FILES: usize = 4096;
/// The most bytes all the files of one `.slamhud` unpack to.
pub const MAX_UNPACKED_BYTES: u64 = 256 << 20;

/// Prefix of the folder an import unpacks into before it gets its id; the store's list
/// skips it (a layout id has no `.`).
pub(super) const IMPORT_PREFIX: &str = ".import-";

/// Why an export or an import failed.
#[derive(Debug)]
pub enum PackageError {
    /// The file or its unpacked content is over the limits.
    TooLarge,
    TooManyFiles,
    /// No `layout.json` in the archive.
    NoLayout,
    Layout(LayoutError),
    /// A lazer skin's layout file that does not parse (ADR-0198).
    Lazer(String),
    Archive(ArchiveError),
    Store(StoreError),
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(f, "the layout file is too large"),
            Self::TooManyFiles => write!(f, "the layout file has too many files"),
            Self::NoLayout => write!(f, "no {LAYOUT_FILE} in the layout file"),
            Self::Layout(e) => write!(f, "{e}"),
            Self::Lazer(e) => write!(f, "{e}"),
            Self::Archive(e) => write!(f, "archive: {e}"),
            Self::Store(e) => write!(f, "{e}"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for PackageError {}

impl From<ArchiveError> for PackageError {
    fn from(e: ArchiveError) -> Self {
        Self::Archive(e)
    }
}

impl From<StoreError> for PackageError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<LayoutError> for PackageError {
    fn from(e: LayoutError) -> Self {
        Self::Layout(e)
    }
}

type Result<T> = std::result::Result<T, PackageError>;

fn io<T>(path: &Path, r: io::Result<T>) -> Result<T> {
    r.map_err(|source| PackageError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Whether a file in `sprites/` is taken: images (checked by `image_ok`) and `skin.ini`;
/// GIFs in a results layout (ADR-0302).
fn sprite_kind(name: &str, section: super::Section) -> Option<bool> {
    let file = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
    if file == "skin.ini" {
        return Some(false);
    }
    let extension = file.rsplit_once('.')?.1;
    let gif = section == super::Section::Results && extension == "gif";
    (matches!(extension, "png" | "jpg" | "jpeg") || gif).then_some(true)
}

/// `name` made safe as a file name on Windows and Unix: reserved characters become `_`,
/// trailing dots and spaces go, a reserved device name gets a `_`; `layout` when empty.
pub fn file_stem(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    out = out.trim_start().trim_end_matches(['.', ' ']).to_owned();
    if out.is_empty() {
        return "layout".to_owned();
    }
    let device = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((device.starts_with("COM") || device.starts_with("LPT"))
            && device.len() == 4
            && device.as_bytes()[3].is_ascii_digit());
    if reserved {
        out.push('_');
    }
    out
}

/// A new folder in the system's temporary one, removed on drop.
struct Temporary(PathBuf);

impl Temporary {
    fn new() -> Result<Temporary> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("slam-hud-{}-{n}", std::process::id()));
        io(&dir, fs::create_dir(&dir))?;
        Ok(Temporary(dir))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The files of `dir` and its subfolders as `(name relative to base, path)`, sorted by name.
/// Symbolic links are left out, as when a layout is duplicated.
fn collect_files(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    let read = match fs::read_dir(dir) {
        Ok(read) => read,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(source) => {
            return Err(PackageError::Io {
                path: dir.to_path_buf(),
                source,
            });
        }
    };
    for entry in read.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let Some(file_name) = entry.file_name().to_str().map(str::to_owned) else {
            tracing::warn!(path = %entry.path().display(), "HUD layout export: skipping a non-UTF-8 name");
            continue;
        };
        let name = format!("{prefix}/{file_name}");
        if kind.is_file() {
            out.push((name, entry.path()));
        } else if kind.is_dir() {
            collect_files(&entry.path(), &name, out)?;
        }
    }
    Ok(())
}

impl LayoutStore {
    /// The `.slamhud` bytes of a layout: its `layout.json` at the current version and its
    /// `sprites/`; a built-in's are the skin's of [`LayoutStore::with_sprites_of`], if any.
    pub fn package(&self, id: &LayoutId) -> Result<Vec<u8>> {
        let mut layout = self.load(id)?;
        layout.version = LAYOUT_VERSION;
        let mut files = Vec::new();
        let copied = match (self.sprites_dir(id), &self.sprites_from) {
            (Some(sprites), _) => {
                collect_files(&sprites, SPRITES_DIR, &mut files)?;
                None
            }
            (None, Some(skin)) => {
                let dir = Temporary::new()?;
                super::sprites::copy(self.section.elements_mut(&mut layout), skin, &dir.0)?;
                collect_files(&dir.0, SPRITES_DIR, &mut files)?;
                Some(dir)
            }
            (None, None) => None,
        };
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let mut writer = ArchiveWriter::new(Cursor::new(Vec::new()));
        writer.add_file(LAYOUT_FILE, hud_layout::to_json(&layout).as_bytes())?;
        for (name, path) in &files {
            let data = io(path, fs::read(path))?;
            writer.add_file(name, &data)?;
        }
        drop(copied);
        Ok(writer.finish()?.into_inner())
    }

    /// Writes a layout to `<exports>/<stem>.slamhud`, or `<stem> (2).slamhud`, ... when
    /// taken, where `stem` is `title` made safe as a file name; returns the file.
    pub fn export(&self, id: &LayoutId, title: &str, exports: &Path) -> Result<PathBuf> {
        let bytes = self.package(id)?;
        io(exports, fs::create_dir_all(exports))?;
        let stem = file_stem(title);
        let extension = extension(self.section);
        for n in 1..=10_000u32 {
            let name = if n == 1 {
                format!("{stem}.{extension}")
            } else {
                format!("{stem} ({n}).{extension}")
            };
            let path = exports.join(name);
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => {
                    let written = {
                        use std::io::Write;
                        let mut file = file;
                        file.write_all(&bytes).and_then(|()| file.sync_all())
                    };
                    if let Err(source) = written {
                        let _ = fs::remove_file(&path);
                        return Err(PackageError::Io { path, source });
                    }
                    return Ok(path);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(source) => return Err(PackageError::Io { path, source }),
            }
        }
        Err(PackageError::Io {
            path: exports.to_path_buf(),
            source: io::Error::new(io::ErrorKind::AlreadyExists, "no free file name"),
        })
    }

    /// Imports the `.slamhud` file at `path` as a new user layout, named as in the file or
    /// `<name> (2)`, ... when taken; returns its id. `image_ok` decides whether an image in
    /// `sprites/` decodes: one that does not is left out with a warning. Nothing is left
    /// behind on failure. Only blank names are replaced by `unnamed_layout`.
    pub fn import(
        &self,
        path: &Path,
        image_ok: &dyn Fn(&[u8]) -> bool,
        unnamed_layout: &str,
    ) -> Result<LayoutId> {
        let file = io(path, File::open(path))?;
        let size = io(path, file.metadata())?.len();
        if size > MAX_PACKAGE_BYTES {
            return Err(PackageError::TooLarge);
        }
        self.import_from(BufReader::new(file), image_ok, unnamed_layout)
    }

    /// [`LayoutStore::import`] from a reader of the archive.
    pub fn import_from<R: io::Read + io::Seek>(
        &self,
        reader: R,
        image_ok: &dyn Fn(&[u8]) -> bool,
        unnamed_layout: &str,
    ) -> Result<LayoutId> {
        let mut archive = ArchiveReader::new(reader)?;
        for warning in archive.warnings() {
            tracing::warn!("HUD layout import: {warning:?}");
        }
        let entries = archive.entries().to_vec();
        if entries.len() > MAX_FILES {
            return Err(PackageError::TooManyFiles);
        }
        let declared: u64 = entries.iter().map(|e| e.size).sum();
        if declared > MAX_UNPACKED_BYTES {
            return Err(PackageError::TooLarge);
        }
        let layout_entry = archive
            .find(LAYOUT_FILE)
            .cloned()
            .ok_or(PackageError::NoLayout)?;
        let text = archive.read_entry(&layout_entry)?;
        let text = String::from_utf8(text).map_err(|_| PackageError::NoLayout)?;
        let mut layout = hud_layout::from_json(&text)?;
        layout.version = LAYOUT_VERSION;
        // A results layout's file carries the results screen, a HUD's the HUD (ADR-0305).
        let wrong = match self.section {
            super::Section::Results => layout.results.is_empty(),
            super::Section::Hud => layout.gameplay.is_empty() && !layout.results.is_empty(),
        };
        if wrong {
            return Err(PackageError::NoLayout);
        }
        let base = if layout.name.trim().is_empty() {
            unnamed_layout.to_owned()
        } else {
            layout.name.clone()
        };
        layout.name = unique_copy_name(
            |n| match n {
                None => base.clone(),
                Some(n) => format!("{base} ({n})"),
            },
            |name| self.name_taken(name, None),
        );

        io(&self.root, fs::create_dir_all(&self.root))?;
        let temp = self.claim_temp()?;
        let result = (|| -> Result<LayoutId> {
            let sprites = temp.join(SPRITES_DIR);
            io(&sprites, fs::create_dir(&sprites))?;
            let mut unpacked = layout_entry.size;
            let prefix = format!("{SPRITES_DIR}/");
            for entry in &entries {
                if entry.name.eq_ignore_ascii_case(LAYOUT_FILE) {
                    continue;
                }
                let lower = entry.name.to_ascii_lowercase();
                let Some(rest) = lower
                    .starts_with(&prefix)
                    .then(|| &entry.name[prefix.len()..])
                else {
                    tracing::warn!(name = %entry.name, "HUD layout import: skipping a file outside sprites/");
                    continue;
                };
                let Some(is_image) = sprite_kind(rest, self.section) else {
                    tracing::warn!(name = %entry.name, "HUD layout import: skipping a file that is not an image or skin.ini");
                    continue;
                };
                let data = archive.read_entry(entry)?;
                unpacked += data.len() as u64;
                if unpacked > MAX_UNPACKED_BYTES {
                    return Err(PackageError::TooLarge);
                }
                if is_image && !image_ok(&data) {
                    tracing::warn!(name = %entry.name, "HUD layout import: skipping an image that does not decode");
                    continue;
                }
                // The reader's names have only normal components (ADR-0030).
                let dest = sprites.join(rest);
                if let Some(folder) = dest.parent() {
                    io(folder, fs::create_dir_all(folder))?;
                }
                io(&dest, fs::write(&dest, &data))?;
            }
            let file = temp.join(LAYOUT_FILE);
            io(&file, fs::write(&file, hud_layout::to_json(&layout)))?;
            self.settle(&temp, &super::slug(&layout.name))
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&temp);
        }
        result
    }

    /// Creates a new empty folder for an import to fill.
    pub(super) fn claim_temp(&self) -> Result<PathBuf> {
        for n in 0..10_000u32 {
            let dir = self
                .root
                .join(format!("{IMPORT_PREFIX}{}-{n}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(dir),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(source) => return Err(PackageError::Io { path: dir, source }),
            }
        }
        Err(PackageError::Io {
            path: self.root.clone(),
            source: io::Error::new(io::ErrorKind::AlreadyExists, "no free folder name"),
        })
    }

    /// Renames the filled folder `temp` to the first free id from `base`.
    pub(super) fn settle(&self, temp: &Path, base: &str) -> Result<LayoutId> {
        for n in 1..=10_000u32 {
            let candidate = if n == 1 {
                base.to_owned()
            } else {
                format!("{base}-{n}")
            };
            let dir = self.root.join(&candidate);
            // A layout folder is never empty, and renaming onto a folder that is not empty
            // fails, so an existing layout is never replaced.
            if dir.exists() {
                continue;
            }
            match fs::rename(temp, &dir) {
                Ok(()) => return Ok(LayoutId(candidate)),
                Err(_) if dir.exists() => {}
                Err(source) => return Err(PackageError::Io { path: dir, source }),
            }
        }
        Err(PackageError::Io {
            path: self.root.clone(),
            source: io::Error::new(io::ErrorKind::AlreadyExists, "no free layout id"),
        })
    }
}

#[cfg(test)]
mod tests;
