//! File associations registered from the app (ADR-0204): the entries to write for the
//! Windows registry and for XDG, how to write and take them off, and the thread that does it
//! so the update tick never waits on the registry or on `update-mime-database`.
//!
//! The builders are plain functions of the executable's path and compile everywhere; the
//! appliers are behind `cfg`.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

/// One kind of file SLAM opens, by what the OS knows it as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssocKind {
    /// The end of the Windows ProgID (`SLAM.<suffix>`).
    pub suffix: &'static str,
    /// The extensions of the kind, without the dot, lowercase.
    pub extensions: &'static [&'static str],
    /// The freedesktop MIME type.
    pub mime: &'static str,
    /// What the OS shows as the file's type, in its own language.
    pub description: &'static str,
    description_ru: &'static str,
    description_zh_cn: &'static str,
    /// Whether the files are zip archives (the MIME type is a subclass of zip).
    pub archive: bool,
}

/// The kinds, matching [`crate::import::classify`].
pub const KINDS: [AssocKind; 5] = [
    AssocKind {
        suffix: "osk",
        extensions: &["osk"],
        mime: "application/x-osu-skin-archive",
        description: "osu! skin archive",
        description_ru: "Архив скина osu!",
        description_zh_cn: "osu! 皮肤压缩包",
        archive: true,
    },
    AssocKind {
        suffix: "osz",
        extensions: &["osz", "olz"],
        mime: "application/x-osu-beatmap-archive",
        description: "osu! beatmap archive",
        description_ru: "Архив карт osu!",
        description_zh_cn: "osu! 谱面压缩包",
        archive: true,
    },
    AssocKind {
        suffix: "osr",
        extensions: &["osr"],
        mime: "application/x-osu-replay",
        description: "osu! replay",
        description_ru: "Повтор osu!",
        description_zh_cn: "osu! 回放",
        archive: false,
    },
    AssocKind {
        suffix: "slamhud",
        extensions: &["slamhud"],
        mime: "application/x-slam-hud-layout",
        description: "SLAM HUD layout",
        description_ru: "Раскладка HUD в SLAM",
        description_zh_cn: "SLAM HUD 布局",
        archive: true,
    },
    AssocKind {
        suffix: "slamresults",
        extensions: &["slamresults"],
        mime: "application/x-slam-results-layout",
        description: "SLAM results layout",
        description_ru: "Раскладка результатов SLAM",
        description_zh_cn: "SLAM 结算界面布局",
        archive: true,
    },
];

impl AssocKind {
    /// Whether the extension exists only because of SLAM (nobody else owns it).
    pub fn own_extension(&self) -> bool {
        matches!(self.suffix, "slamhud" | "slamresults")
    }

    /// The Windows ProgID of the kind.
    pub fn prog_id(&self) -> String {
        format!("SLAM.{}", self.suffix)
    }
}

/// One registry value under `HKEY_CURRENT_USER\Software\Classes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegEntry {
    /// The key, relative to `Software\Classes`, with `\` between its parts.
    pub key: String,
    /// The value's name; `None` is the key's default value.
    pub name: Option<String>,
    /// The string (`REG_SZ`) the value holds.
    pub data: String,
}

fn entry(key: impl Into<String>, name: Option<&str>, data: impl Into<String>) -> RegEntry {
    RegEntry {
        key: key.into(),
        name: name.map(str::to_owned),
        data: data.into(),
    }
}

/// Everything the Windows registration of `exe` writes (ADR-0204).
pub fn windows_entries(exe: &Path) -> Vec<RegEntry> {
    windows_entries_for(exe, crate::i18n::system_language())
}

fn windows_entries_for(exe: &Path, language: &str) -> Vec<RegEntry> {
    let exe = exe.to_string_lossy();
    let mut entries = Vec::new();
    for kind in KINDS {
        let prog = kind.prog_id();
        let description = match language {
            "ru" => kind.description_ru,
            "zh-CN" => kind.description_zh_cn,
            _ => kind.description,
        };
        entries.push(entry(prog.clone(), None, description));
        entries.push(entry(
            format!("{prog}\\DefaultIcon"),
            None,
            format!("\"{exe}\",0"),
        ));
        entries.push(entry(
            format!("{prog}\\shell\\open\\command"),
            None,
            format!("\"{exe}\" \"%1\""),
        ));
        for ext in kind.extensions {
            entries.push(entry(format!(".{ext}\\OpenWithProgids"), Some(&prog), ""));
            entries.push(entry(format!(".{ext}"), None, prog.clone()));
        }
    }
    entries
}

/// What the registry holds for one extension key before it is unregistered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtState {
    /// The key's default value, if set.
    pub default: Option<String>,
    /// Names of the values in the key, the default value (`""`) included.
    pub values: Vec<String>,
    /// Names of the subkeys.
    pub subkeys: Vec<String>,
    /// Names of the values in its `OpenWithProgids` subkey.
    pub progids: Vec<String>,
    /// Names of the subkeys of its `OpenWithProgids`.
    pub progid_subkeys: Vec<String>,
    /// Whether every list above was read whole; when not, nothing is deleted as a tree.
    pub readable: bool,
}

/// One step of unregistering an extension, keys relative to `Software\Classes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoveStep {
    /// Delete a value (`None`: the key's default value).
    Value { key: String, name: Option<String> },
    /// Delete a key with everything under it.
    Tree { key: String },
}

/// What unregistering `ext` of the kind with ProgID `prog` removes. Our values always go;
/// `.slamhud` and `.slamresults` are SLAM's own extensions, so the key goes whole when
/// nothing else is left in it.
pub fn removal_plan(
    prog: &str,
    ext: &str,
    own_extension: bool,
    state: &ExtState,
) -> Vec<RemoveStep> {
    let dotted = format!(".{ext}");
    let progids_key = format!("{dotted}\\OpenWithProgids");
    let owned = state
        .default
        .as_deref()
        .is_some_and(|d| d.eq_ignore_ascii_case(prog));
    if own_extension && state.readable && state.progid_subkeys.is_empty() {
        // A default of another type (not a string) reads as `None` but is in the values.
        let has_default = state.values.iter().any(String::is_empty);
        // An empty default string counts as ours.
        let default_ours = match state.default.as_deref() {
            Some(d) => d.is_empty() || d.eq_ignore_ascii_case(prog),
            None => !has_default,
        };
        let others_in_progids = state.progids.iter().any(|n| !n.eq_ignore_ascii_case(prog));
        let other_values = state.values.iter().any(|n| !n.is_empty());
        let other_subkeys = state
            .subkeys
            .iter()
            .any(|n| !n.eq_ignore_ascii_case("OpenWithProgids"));
        if default_ours && !others_in_progids && !other_values && !other_subkeys {
            return vec![RemoveStep::Tree { key: dotted }];
        }
    }
    let mut plan = vec![RemoveStep::Value {
        key: progids_key,
        name: Some(prog.to_owned()),
    }];
    if owned {
        plan.push(RemoveStep::Value {
            key: dotted,
            name: None,
        });
    }
    plan
}

/// Every MIME type, in table order.
pub fn mime_types() -> Vec<&'static str> {
    KINDS.iter().map(|k| k.mime).collect()
}

/// The shared-mime-info package (`mime/packages/slam.xml`) describing the kinds.
pub fn mime_xml() -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n",
    );
    for kind in KINDS {
        xml.push_str(&format!("  <mime-type type=\"{}\">\n", kind.mime));
        xml.push_str(&format!("    <comment>{}</comment>\n", kind.description));
        for (lang, text) in [
            ("ru", kind.description_ru),
            ("zh-CN", kind.description_zh_cn),
        ] {
            xml.push_str(&format!(
                "    <comment xml:lang=\"{lang}\">{text}</comment>\n"
            ));
        }
        if kind.archive {
            xml.push_str("    <sub-class-of type=\"application/zip\"/>\n");
        }
        for ext in kind.extensions {
            xml.push_str(&format!("    <glob pattern=\"*.{ext}\" weight=\"60\"/>\n"));
        }
        xml.push_str("  </mime-type>\n");
    }
    xml.push_str("</mime-info>\n");
    xml
}

/// `exe` as a quoted `Exec` argument of a desktop entry: the characters the Desktop Entry
/// specification reserves inside quotes get a backslash, `%` is doubled (field codes), and
/// then every backslash is doubled again for the file's own string escaping.
pub fn desktop_exec_argument(exe: &str) -> String {
    let mut quoted = String::with_capacity(exe.len() + 2);
    for c in exe.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    format!("\"{}\"", quoted.replace('\\', "\\\\"))
}

/// The desktop entry with `exec` as its `Exec` line.
pub fn desktop_entry_with_exec(exec: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=SLAM\n\
         Comment=Rhythm game client for osu!standard beatmaps\n\
         Comment[ru]=Клиент ритм-игры для карт osu!standard\n\
         Comment[zh_CN]=支持 osu!standard 谱面的节奏游戏客户端\n\
         Exec={exec}\n\
         Icon=slam\n\
         Categories=Game;\n\
         Terminal=false\n\
         MimeType={};\n",
        mime_types().join(";")
    )
}

/// The `slam.desktop` written for `exe`.
pub fn desktop_entry(exe: &Path) -> String {
    let exec = desktop_exec_argument(&exe.to_string_lossy());
    desktop_entry_with_exec(&format!("{exec} %F"))
}

/// The executable the associations open: the AppImage file inside an AppImage (its
/// `current_exe()` points into a mount that goes away), else `current_exe()`.
pub fn exe_path() -> Option<PathBuf> {
    exe_path_with(|name| std::env::var_os(name), std::env::current_exe().ok())
}

/// [`exe_path`] with the environment and the current executable given.
pub fn exe_path_with(
    var: impl Fn(&str) -> Option<OsString>,
    current: Option<PathBuf>,
) -> Option<PathBuf> {
    match var("APPIMAGE") {
        Some(path) if !path.is_empty() => Some(PathBuf::from(path)),
        _ => current,
    }
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{is_current, register, unregister};

#[cfg(target_os = "linux")]
pub mod xdg;
#[cfg(target_os = "linux")]
pub use xdg::{is_current, register, unregister};

/// No associations are written on this platform.
#[cfg(not(any(windows, target_os = "linux")))]
mod unsupported {
    use std::io;
    use std::path::Path;

    pub fn register(_exe: &Path) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            crate::failure::Failure::known(
                "error-unsupported",
                "file associations are not supported on this platform",
            ),
        ))
    }

    pub fn unregister() -> io::Result<()> {
        register(Path::new(""))
    }

    pub fn is_current(_exe: &Path) -> bool {
        false
    }
}
#[cfg(not(any(windows, target_os = "linux")))]
pub use unsupported::{is_current, register, unregister};

/// What the thread is asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// The player turned the setting on.
    Register,
    /// The player turned it off.
    Unregister,
    /// Start with the setting on: rewrite the entries only if they differ.
    SelfHeal,
}

/// What a job came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Registered,
    Unregistered,
    /// A self-heal rewrote the entries (silent).
    Healed,
    /// A self-heal found them as they should be (silent).
    Current,
    /// The reason and any system details.
    Failed(crate::failure::Failure),
}

/// Does `job` for real: on the OS, for the current executable.
pub fn execute(job: Job) -> Outcome {
    let failed = |e: io::Error| Outcome::Failed(e.into());
    let Some(exe) = exe_path() else {
        return Outcome::Failed(crate::failure::Failure::known(
            "file-assoc-error-exe",
            "the path of the executable is unknown",
        ));
    };
    match job {
        Job::Register => register(&exe).map_or_else(failed, |()| Outcome::Registered),
        Job::Unregister => unregister().map_or_else(failed, |()| Outcome::Unregistered),
        Job::SelfHeal if is_current(&exe) => Outcome::Current,
        Job::SelfHeal => register(&exe).map_or_else(failed, |()| Outcome::Healed),
    }
}

/// The update thread's end of the `slam-file-assoc` thread. The thread ends when this is
/// dropped.
pub struct FileAssocLink {
    jobs: Option<Sender<Job>>,
    results: Receiver<Outcome>,
    thread: Option<JoinHandle<()>>,
}

impl FileAssocLink {
    /// Starts the thread doing the jobs on the OS.
    pub fn spawn() -> io::Result<FileAssocLink> {
        FileAssocLink::spawn_with(Box::new(execute))
    }

    /// Starts the thread with `run` doing the jobs, for tests.
    pub fn spawn_with(mut run: Box<dyn FnMut(Job) -> Outcome + Send>) -> io::Result<FileAssocLink> {
        let (jobs, job_rx) = channel::<Job>();
        let (result_tx, results) = channel::<Outcome>();
        let thread = std::thread::Builder::new()
            .name("slam-file-assoc".to_owned())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    if result_tx.send(run(job)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(FileAssocLink {
            jobs: Some(jobs),
            results,
            thread: Some(thread),
        })
    }

    /// Hands the thread a job.
    pub fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // A send fails only after the thread stopped, when nobody needs the job.
            let _ = jobs.send(job);
        }
    }

    /// The next outcome, if one is ready. Does not block.
    pub fn poll(&self) -> Option<Outcome> {
        self.results.try_recv().ok()
    }
}

impl Drop for FileAssocLink {
    fn drop(&mut self) {
        // Closing the channel ends the thread after its current job; not joined, so that
        // quitting never waits on a slow `update-mime-database`.
        self.jobs = None;
        self.thread = None;
    }
}

#[cfg(test)]
mod tests;
