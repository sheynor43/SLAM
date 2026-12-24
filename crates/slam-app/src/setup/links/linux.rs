//! Linux: the menu entry shares its file with the associations ([`xdg`]), the desktop has a
//! copy of it, and `slam` in a terminal is a link in `~/.local/bin`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::file_assoc::xdg::{self, Menu, Runner};
use crate::setup::Links;

/// The folders the shortcuts go to.
#[derive(Clone, Debug)]
pub struct Places {
    /// `$XDG_DATA_HOME`.
    pub data: PathBuf,
    pub desktop: Option<PathBuf>,
    /// `~/.local/bin`.
    pub bin: Option<PathBuf>,
    /// Whether an AppImage can mount itself here.
    pub fuse: bool,
}

impl Places {
    pub fn detect() -> Option<Places> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute());
        Some(Places {
            data: xdg::data_home()?,
            desktop: desktop_folder(home.as_deref()),
            bin: home.map(|home| home.join(".local/bin")),
            fuse: has_fuse(),
        })
    }
}

/// The desktop's folder, whatever it is called in the player's language.
fn desktop_folder(home: Option<&Path>) -> Option<PathBuf> {
    let home = home?;
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|config| config.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    let named = fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|text| desktop_of(&text, home));
    named
        .or_else(|| Some(home.join("Desktop")))
        // The home folder itself means there is no desktop.
        .filter(|desktop| desktop != home && desktop.is_dir())
}

/// `XDG_DESKTOP_DIR` of a `user-dirs.dirs`.
pub(crate) fn desktop_of(text: &str, home: &Path) -> Option<PathBuf> {
    let value = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("XDG_DESKTOP_DIR="))?
        .trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(PathBuf::from(value)).filter(|path| path.is_absolute()),
    }
}

/// Whether an AppImage can mount itself: the kernel has FUSE and the tool that lets a player
/// use it is installed.
pub fn has_fuse() -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    Path::new("/dev/fuse").exists()
        && std::env::split_paths(&path).any(|folder| {
            ["fusermount3", "fusermount"]
                .iter()
                .any(|tool| folder.join(tool).is_file())
        })
}

/// How many graphics cards there are.
pub fn graphics_cards() -> usize {
    fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix("renderD"))
                .is_some_and(|number| number.bytes().all(|b| b.is_ascii_digit()))
        })
        .count()
}

const SHORTCUT: &str = "slam.desktop";
const COMMAND: &str = "slam";

fn points_at(link: &Path, exe: &Path) -> bool {
    fs::read_link(link).is_ok_and(|target| target == exe)
}

/// Makes the shortcuts to `exe` as `links` says, and takes away the ones it does not want.
pub fn apply(places: &Places, exe: &Path, links: Links, runner: &mut dyn Runner) -> io::Result<()> {
    let menu = Menu {
        discrete_gpu: links.discrete_gpu,
        unpack: !places.fuse,
    };
    if links.menu {
        xdg::add_menu_in(&places.data, exe, menu, runner)?;
    } else {
        xdg::leave_menu_in(&places.data, exe, runner)?;
    }
    if let Some(desktop) = &places.desktop {
        let shortcut = desktop.join(SHORTCUT);
        if links.desktop {
            xdg::write_shortcut(&places.data, &shortcut, exe, menu)?;
        } else {
            xdg::remove_shortcut(&shortcut, exe)?;
        }
    }
    if let Some(bin) = &places.bin {
        let command = bin.join(COMMAND);
        if links.command {
            fs::create_dir_all(bin)?;
            let old = fs::read_link(&command)
                .is_ok_and(|target| target.file_name() == Some(crate::setup::EXE.as_ref()));
            if old {
                fs::remove_file(&command)?;
            }
            // Fails on a `slam` that is something else.
            std::os::unix::fs::symlink(exe, &command)?;
        } else if points_at(&command, exe) {
            fs::remove_file(&command)?;
        }
    }
    Ok(())
}

/// Takes away every shortcut to `exe`, and its associations.
pub fn forget(places: &Places, exe: &Path, runner: &mut dyn Runner) -> io::Result<()> {
    // Both, whatever becomes of the first.
    let shortcuts = apply(places, exe, Links::default(), runner);
    let entry = xdg::forget_in(&places.data, exe, runner);
    shortcuts.and(entry)
}

/// Turns the shortcuts and the associations of `from` to `to`.
pub fn follow(
    places: &Places,
    from: &Path,
    to: &Path,
    links: Links,
    runner: &mut dyn Runner,
) -> io::Result<()> {
    if xdg::opens_in(&places.data, from) {
        xdg::register_in(&places.data, to, runner)?;
    }
    apply(places, to, links, runner)
}
