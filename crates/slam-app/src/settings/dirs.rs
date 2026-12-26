//! Where the settings and the user data live.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The platform family that decides the directory layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// `%APPDATA%\SLAM`.
    Windows,
    /// XDG directories.
    Unix,
}

impl Os {
    /// The OS this build runs on.
    pub fn current() -> Os {
        if cfg!(windows) { Os::Windows } else { Os::Unix }
    }
}

/// The resolved directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
    /// Holds `slam.toml`.
    pub config: PathBuf,
    /// Holds the user data.
    pub data: PathBuf,
    /// Both are next to the executable (a `portable` file is there).
    pub portable: bool,
}

/// Name of the marker file that makes an installation portable.
pub const PORTABLE_MARKER: &str = "portable";

/// An absolute, non-empty path from the environment variable `name`, per the XDG rule that
/// empty and relative values are ignored.
pub(super) fn absolute_env(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    let value = env(name)?;
    if value.is_empty() {
        return None;
    }
    let path = PathBuf::from(value);
    path.is_absolute().then_some(path)
}

/// Resolves the directories from the given environment; touches nothing itself.
pub fn resolve(
    env: &dyn Fn(&str) -> Option<OsString>,
    exe_dir: Option<&Path>,
    exists: &dyn Fn(&Path) -> bool,
    os: Os,
) -> Option<Dirs> {
    if let Some(dir) = exe_dir
        && exists(&dir.join(PORTABLE_MARKER))
    {
        return Some(Dirs {
            config: dir.to_path_buf(),
            data: dir.to_path_buf(),
            portable: true,
        });
    }
    match os {
        Os::Windows => {
            let base = env("APPDATA").filter(|v| !v.is_empty())?;
            let dir = PathBuf::from(base).join("SLAM");
            Some(Dirs {
                config: dir.clone(),
                data: dir,
                portable: false,
            })
        }
        Os::Unix => {
            let home = absolute_env(env, "HOME");
            let config = absolute_env(env, "XDG_CONFIG_HOME")
                .or_else(|| home.as_ref().map(|h| h.join(".config")))?;
            let data = absolute_env(env, "XDG_DATA_HOME")
                .or_else(|| home.as_ref().map(|h| h.join(".local").join("share")))?;
            Some(Dirs {
                config: config.join("slam"),
                data: data.join("slam"),
                portable: false,
            })
        }
    }
}

/// Beside the settings file, the folder the data is in when it is not the usual one
/// (ADR-0270).
pub const POINTER: &str = "data-folder.txt";
/// The files of the data folder's move beside the settings file: [`POINTER`], a move that is
/// not finished, and both as they are being written.
pub const MARKERS: [&str; 4] = [
    POINTER,
    "data-folder.move",
    "data-folder.txt.tmp",
    "data-folder.move.tmp",
];

/// The folder the pointer of `usual` names, if there is one.
pub(crate) fn read_pointer(usual: &Dirs) -> Option<PathBuf> {
    let text = std::fs::read_to_string(usual.config.join(POINTER)).ok()?;
    // A folder's name may end in a space.
    let path = PathBuf::from(text.strip_suffix('\n').unwrap_or(&text));
    path.is_absolute().then_some(path)
}

impl Dirs {
    /// The directories of this run, with the data where the player moved it (ADR-0270). The
    /// first call decides for all: a folder does not change under a running game.
    pub fn detect() -> Option<Dirs> {
        static FOUND: std::sync::OnceLock<Option<Dirs>> = std::sync::OnceLock::new();
        FOUND
            .get_or_init(|| {
                let mut dirs = Dirs::usual()?;
                if !dirs.portable
                    && let Some(folder) = read_pointer(&dirs).filter(|folder| folder.is_dir())
                {
                    dirs.data = folder;
                }
                Some(dirs)
            })
            .clone()
    }

    /// Resolves from the real environment, executable location and file system, whatever the
    /// player moved.
    pub fn usual() -> Option<Dirs> {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        resolve(
            &|name| std::env::var_os(name),
            exe_dir.as_deref(),
            &|path| path.exists(),
            Os::current(),
        )
    }

    /// [`Dirs::usual`] of an installed game, whatever is beside the running file: the
    /// installer may be started from a portable copy's folder (ADR-0284).
    pub fn installed() -> Option<Dirs> {
        resolve(
            &|name| std::env::var_os(name),
            None,
            &|_| false,
            Os::current(),
        )
    }

    /// The settings file.
    pub fn settings_file(&self) -> PathBuf {
        self.config.join(super::FILE_NAME)
    }

    /// Where caches are kept: thumbnails and the like (ARCHITECTURE §17).
    pub fn cache(&self) -> PathBuf {
        self.data.join("cache")
    }

    /// Where replays are saved (ARCHITECTURE §17).
    pub fn replays(&self) -> PathBuf {
        self.data.join("replays")
    }

    /// Where screenshots are saved (ADR-0206).
    pub fn screenshots(&self) -> PathBuf {
        self.data.join("screenshots")
    }

    /// The player's own interface sounds (ADR-0255).
    pub fn sounds(&self) -> PathBuf {
        self.data.join("sounds")
    }

    /// The user's HUD layouts (ADR-0109).
    pub fn hud_layouts(&self) -> PathBuf {
        self.data.join("hud-layouts")
    }

    /// Where the player's own results layouts are kept (ADR-0301).
    pub fn results_layouts(&self) -> PathBuf {
        self.data.join("results-layouts")
    }

    /// Where skin profiles are kept (ADR-0192).
    pub fn skin_profiles(&self) -> PathBuf {
        self.data.join("skin-profiles")
    }

    /// The player's playlists (ADR-0232).
    pub fn playlists(&self) -> PathBuf {
        self.data.join(crate::playlists::FILE_NAME)
    }

    /// Where local scores are saved, a file per beatmap (ADR-0125).
    pub fn scores(&self) -> PathBuf {
        self.data.join("scores")
    }
}
