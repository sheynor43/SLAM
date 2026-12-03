//! Skin profiles: the JSON file that picks a base skin and per-element sources (ADR-0192).
//!
//! One profile is one file, `<data>/skin-profiles/<name>.json`. A profile names the skin
//! folder that supplies everything by default (`base`) and, per [`registry`] element, where
//! that element comes from instead: another skin folder, the loose files of the configured
//! files folder, or the bundled default skin.
//!
//! The format is deliberately small and forgiving: an entry that names an unknown element or
//! carries a value this build does not understand is skipped with a warning, so a profile
//! written by a newer build still opens. Only a `format` this build does not read at all
//! ([`ProfileError::UnsupportedFormat`]) is fatal, together with a file that is not JSON.
//!
//! ```json
//! { "format": 1, "base": "Rafis", "overrides": { "cursor": { "skin": "WhiteCat" } } }
//! ```

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::chain::SkinChain;
use crate::registry;
use crate::skin::{LoadError, Skin};

/// The profile file format this build reads and writes.
pub const FORMAT: u32 = 1;

/// One skin profile: a base skin and per-element sources.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SkinProfile {
    /// Folder name inside the skins folder; `None` is the bundled default skin.
    pub base: Option<String>,
    /// Element ID ([`registry::element`]) to the source of that element.
    pub overrides: BTreeMap<String, ElementSource>,
}

/// Where one element's files come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementSource {
    /// A folder inside the skins folder, named as it is on disk.
    Skin(String),
    /// The files folder, which holds loose elements outside any skin folder.
    Files,
    /// The bundled default skin.
    Default,
}

/// A profile file could not be read or written.
#[derive(Debug, Error)]
pub enum ProfileError {
    /// The file could not be read or written.
    #[error("cannot access the skin profile file: {0}")]
    Io(#[from] io::Error),
    /// The text is not JSON, or lacks a required field such as `format`.
    #[error("invalid skin profile JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// The file was written in a format this build does not read.
    #[error("unsupported skin profile format {0}")]
    UnsupportedFormat(u32),
}

/// The JSON as written on disk, before the entries are validated.
#[derive(Deserialize)]
struct RawProfile {
    format: u32,
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    overrides: BTreeMap<String, Value>,
}

/// The JSON as written on disk: `base` is left out when it has no value.
#[derive(Serialize)]
struct OutProfile<'a> {
    format: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    base: Option<&'a str>,
    overrides: BTreeMap<&'a str, OutSource<'a>>,
}

/// One override in its on-disk shape: one key, holding exactly one value.
#[derive(Serialize)]
#[serde(untagged)]
enum OutSource<'a> {
    Skin { skin: &'a str },
    Files { files: bool },
    Default { default: bool },
}

impl<'a> From<&'a ElementSource> for OutSource<'a> {
    fn from(source: &'a ElementSource) -> Self {
        match source {
            ElementSource::Skin(name) => Self::Skin { skin: name },
            ElementSource::Files => Self::Files { files: true },
            ElementSource::Default => Self::Default { default: true },
        }
    }
}

impl ElementSource {
    /// Reads an override value: an object with exactly one of `"skin": "<folder>"`,
    /// `"files": true` or `"default": true`. `None` for anything else.
    fn from_value(value: &Value) -> Option<Self> {
        let Value::Object(map) = value else {
            return None;
        };
        if map.len() != 1 {
            return None;
        }
        let (key, value) = map.iter().next()?;
        match key.as_str() {
            "skin" => match value {
                // A folder name only: an empty name would mean the skins folder itself, a path
                // would leave it.
                Value::String(name) if is_folder_name(name) => Some(Self::Skin(name.clone())),
                _ => None,
            },
            "files" => matches!(value, Value::Bool(true)).then_some(Self::Files),
            "default" => matches!(value, Value::Bool(true)).then_some(Self::Default),
            _ => None,
        }
    }
}

/// Whether `name` is a plain folder name: not empty, no path separators, not `.` or `..`.
fn is_folder_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != ".."
}

impl SkinProfile {
    /// Reads a profile from JSON text, with the problems it found but could work around.
    ///
    /// An entry whose element is unknown or whose value is malformed is skipped and described
    /// by one English warning; the rest of the profile is still read.
    pub fn from_json(text: &str) -> Result<(Self, Vec<String>), ProfileError> {
        let raw: RawProfile = serde_json::from_str(text)?;
        if raw.format != FORMAT {
            return Err(ProfileError::UnsupportedFormat(raw.format));
        }
        let mut warnings = Vec::new();
        let mut overrides = BTreeMap::new();
        for (id, value) in raw.overrides {
            if registry::element(&id).is_none() {
                warnings.push(format!(
                    "ignoring the override of the unknown skin element \"{id}\""
                ));
                continue;
            }
            match ElementSource::from_value(&value) {
                Some(source) => {
                    overrides.insert(id, source);
                }
                None => warnings.push(format!(
                    "ignoring the override of the skin element \"{id}\": expected one of \
                     {{\"skin\": \"<skin folder>\"}}, {{\"files\": true}} or {{\"default\": true}}"
                )),
            }
        }
        let base = match raw.base {
            Some(name) if !is_folder_name(&name) => {
                warnings.push(format!(
                    "ignoring the base skin \"{name}\": not a folder name"
                ));
                None
            }
            base => base,
        };
        let profile = Self { base, overrides };
        Ok((profile, warnings))
    }

    /// The profile as pretty JSON, in the format this build writes: `format` first, `base`
    /// left out when it has no value, overrides in element ID order.
    pub fn to_json(&self) -> String {
        let overrides = self
            .overrides
            .iter()
            .map(|(id, source)| (id.as_str(), OutSource::from(source)))
            .collect();
        let out = OutProfile {
            format: FORMAT,
            base: self.base.as_deref(),
            overrides,
        };
        serde_json::to_string_pretty(&out).expect("a skin profile always converts to JSON")
    }

    /// Sets the source of element `id`; `None` removes its override, so the element comes
    /// from the base skin again.
    pub fn set_source(&mut self, id: &str, source: Option<ElementSource>) {
        match source {
            Some(source) => {
                self.overrides.insert(id.to_owned(), source);
            }
            None => {
                self.overrides.remove(id);
            }
        }
    }

    /// The source of element `id`, `None` when it comes from the base skin.
    pub fn source(&self, id: &str) -> Option<&ElementSource> {
        self.overrides.get(id)
    }

    /// Reads the profile file at `path`.
    pub fn load(path: &Path) -> Result<(Self, Vec<String>), ProfileError> {
        let text = fs::read_to_string(path)?;
        Self::from_json(&text)
    }

    /// Writes the profile to `path`, creating its folder.
    ///
    /// The text goes to `<path>.tmp` first and is renamed over `path` afterwards, so a
    /// reader never sees a half-written profile.
    pub fn save(&self, path: &Path) -> Result<(), ProfileError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        fs::write(&tmp, self.to_json())?;
        if let Err(e) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
    }

    /// Loads the skins this profile refers to.
    ///
    /// `skins_dir` holds one folder per skin, named as the profile names it; `files_dir` is
    /// the folder of loose element files. A base or an element source that cannot be loaded
    /// is logged and left out, so the element falls back to the base skin (or the base skin
    /// to the bundled default).
    pub fn load_skins(&self, skins_dir: &Path, files_dir: &Path) -> ProfileSkins {
        let base = match &self.base {
            Some(name) => match Skin::load(skins_dir.join(name)) {
                Ok(skin) => Some(skin),
                Err(e) => {
                    tracing::warn!(
                        base = %name,
                        error = %e,
                        "cannot load the base skin of the profile; the default skin is used"
                    );
                    None
                }
            },
            None => None,
        };
        // One load per distinct skin name, shared by every element that names it.
        let mut cache: HashMap<String, Result<Skin, LoadError>> = HashMap::new();
        let mut files: Option<Result<Skin, LoadError>> = None;
        let mut overrides = Vec::with_capacity(self.overrides.len());
        for (id, source) in &self.overrides {
            let skin = match source {
                ElementSource::Default => None,
                ElementSource::Files => {
                    let loaded = files.get_or_insert_with(|| Skin::load(files_dir));
                    match loaded {
                        Ok(skin) => Some(Skin::clone(skin)),
                        Err(e) => {
                            tracing::warn!(
                                element = %id,
                                error = %e,
                                "cannot load the files skin of a profile element; \
                                 it falls back to the base skin"
                            );
                            continue;
                        }
                    }
                }
                ElementSource::Skin(name) => {
                    let loaded = cache
                        .entry(name.clone())
                        .or_insert_with(|| Skin::load(skins_dir.join(name)));
                    match loaded {
                        Ok(skin) => Some(Skin::clone(skin)),
                        Err(e) => {
                            tracing::warn!(
                                element = %id,
                                skin = %name,
                                error = %e,
                                "cannot load the skin of a profile element; \
                                 it falls back to the base skin"
                            );
                            continue;
                        }
                    }
                }
            };
            overrides.push((id.clone(), skin));
        }
        ProfileSkins { base, overrides }
    }
}

/// The skins a [`SkinProfile`] resolved to, with the elements whose source could not be
/// loaded left out.
#[derive(Debug, Clone, Default)]
pub struct ProfileSkins {
    /// The base skin; `None` means the bundled default skin.
    pub base: Option<Skin>,
    /// Element ID to its skin; `None` is the bundled default skin.
    pub overrides: Vec<(String, Option<Skin>)>,
}

impl ProfileSkins {
    /// The chain these skins make: `default` is the bundled default skin, used for every
    /// element no profile entry takes over.
    pub fn into_chain(self, default: Skin) -> SkinChain {
        let mut chain = SkinChain::new(self.base, default);
        for (id, source) in self.overrides {
            chain.set_override(&id, source);
        }
        chain
    }
}
