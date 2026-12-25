use super::*;

/// Folders of its own and a registry branch of its own, both taken away when dropped: the
/// player's Start menu, desktop and Installed apps are never touched.
struct Sandbox {
    dir: PathBuf,
    root: String,
    places: Places,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let dir = std::env::temp_dir().join(format!("slam-links-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = format!(r"Software\SLAM-test-{name}-{}", std::process::id());
        let places = Places {
            start_menu: Some(dir.join("Start Menu")),
            desktop: Some(dir.join("Рабочий стол")),
            uninstall: format!(r"{root}\Uninstall"),
        };
        Sandbox { dir, root, places }
    }

    /// An installed game: its folder with an exe in it.
    fn game(&self, folder: &str) -> PathBuf {
        let folder = self.dir.join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(crate::setup::EXE), b"exe").unwrap();
        folder
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let root = wide(self.root.as_ref());
        // SAFETY: a NUL-terminated path of the test's own key.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, root.as_ptr()) };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn entry(folder: &Path, version: &str) -> Entry {
    Entry {
        version: version.to_owned(),
        folder: folder.to_path_buf(),
        size: 3_000_000,
    }
}

const ALL: Links = Links {
    menu: true,
    desktop: true,
    command: false,
    discrete_gpu: false,
};

#[test]
fn install_makes_both_shortcuts_and_the_entry() {
    let s = Sandbox::new("install");
    let folder = s.game("С пробелом и кириллицей");
    install(&s.places, &folder, ALL, &entry(&folder, "0.2.0")).unwrap();
    let exe = folder.join(crate::setup::EXE);
    for place in [&s.places.start_menu, &s.places.desktop] {
        let at = place.as_ref().unwrap().join(SHORTCUT);
        let target = shortcut_target(&at).expect("a shortcut");
        assert!(same_file(&target, &exe), "{}", target.display());
    }
    assert_eq!(
        read_entry(&s.places),
        Some((folder.clone(), "0.2.0".into()))
    );
    let uninstall = entry_text(&s.places, "UninstallString").unwrap();
    assert_eq!(uninstall, format!("\"{}\" --setup", exe.display()));
}

#[test]
fn shortcuts_not_wanted_are_taken_away_and_others_stay() {
    let s = Sandbox::new("unwanted");
    let folder = s.game("game");
    install(&s.places, &folder, ALL, &entry(&folder, "1")).unwrap();
    // Another program's shortcut of the same name on the desktop.
    let other = s.game("other").join(crate::setup::EXE);
    let desktop = s.places.desktop.as_ref().unwrap().join(SHORTCUT);
    write_shortcut(&desktop, &other).unwrap();
    let menu_only = Links {
        desktop: false,
        ..ALL
    };
    apply(&s.places, &folder.join(crate::setup::EXE), menu_only).unwrap();
    assert!(
        s.places
            .start_menu
            .as_ref()
            .unwrap()
            .join(SHORTCUT)
            .exists()
    );
    assert!(desktop.exists(), "not ours: it stays");
}

#[test]
fn forget_takes_away_only_the_games_own() {
    let s = Sandbox::new("forget");
    let folder = s.game("game");
    install(&s.places, &folder, ALL, &entry(&folder, "1")).unwrap();
    // Another copy's entry is not this game's to take.
    let elsewhere = s.game("elsewhere");
    forget(&s.places, &elsewhere).unwrap();
    assert!(read_entry(&s.places).is_some());
    forget(&s.places, &folder).unwrap();
    assert!(read_entry(&s.places).is_none());
    for place in [&s.places.start_menu, &s.places.desktop] {
        assert!(!place.as_ref().unwrap().join(SHORTCUT).exists());
    }
}

#[test]
fn a_move_turns_the_shortcuts_and_the_entry() {
    let s = Sandbox::new("move");
    let (from, to) = (s.game("from"), s.game("to"));
    install(&s.places, &from, ALL, &entry(&from, "1")).unwrap();
    follow(&s.places, &from, &to, ALL, &entry(&to, "1")).unwrap();
    assert_eq!(read_entry(&s.places).map(|(f, _)| f), Some(to.clone()));
    let at = s.places.start_menu.as_ref().unwrap().join(SHORTCUT);
    assert!(same_file(
        &shortcut_target(&at).unwrap(),
        &to.join(crate::setup::EXE)
    ));
}

#[test]
fn the_entry_follows_the_running_version_of_its_own_copy() {
    let s = Sandbox::new("version");
    let folder = s.game("game");
    write_entry(&s.places, &entry(&folder, "0.1.0")).unwrap();
    // Another copy runs: the entry is not its.
    refresh_entry(&s.places, &s.game("other"), "9.9.9").unwrap();
    assert_eq!(read_entry(&s.places).unwrap().1, "0.1.0");
    refresh_entry(&s.places, &folder, "0.2.0").unwrap();
    assert_eq!(read_entry(&s.places).unwrap().1, "0.2.0");
}

#[test]
fn a_file_is_the_same_by_its_short_name() {
    use ::windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let s = Sandbox::new("short");
    let exe = s.game("a folder of a long name").join(crate::setup::EXE);
    let long = wide(exe.as_os_str());
    let mut short = [0u16; 1024];
    // SAFETY: a NUL-terminated path and a buffer of the length given.
    let len = unsafe { GetShortPathNameW(long.as_ptr(), short.as_mut_ptr(), 1024) } as usize;
    // A disk may keep no short names: then the two are one, which is as good.
    assert!(len > 0 && len < short.len());
    let short = PathBuf::from(String::from_utf16_lossy(&short[..len]));
    assert!(same_file(&short, &exe), "{}", short.display());
    assert!(!same_file(
        &short,
        &s.game("another").join(crate::setup::EXE)
    ));
}
