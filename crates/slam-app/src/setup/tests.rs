use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::files::{Payload, Refusal, check, check_move, install, is_cancel, remove};
use super::*;
use crate::settings::Dirs;

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("slam-setup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Temp(dir.canonicalize().unwrap())
    }

    fn payload(&self, version: &str, bytes: &[u8]) -> Payload {
        let source = self.0.join(format!("source-{version}"));
        fs::write(&source, bytes).unwrap();
        Payload {
            version: version.to_owned(),
            files: vec![(EXE.to_owned(), source)],
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn put(payload: &Payload, folder: &Path) -> io::Result<Record> {
    install(
        payload,
        folder,
        Links::default(),
        &AtomicBool::new(false),
        &|_| {},
    )
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn the_name_of_the_file_makes_it_the_installer() {
    let by_name = |name: &str| wanted(&[], Some(Path::new(name)));
    assert!(by_name("/d/SLAM-Setup-x86_64.AppImage"));
    assert!(by_name("/d/slam-setup (1).exe"));
    assert!(!by_name("/d/SLAM-x86_64.AppImage"));
    assert!(!by_name("/SLAM-Setup/slam.exe"));
    let args = |args: &[&str]| args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
    assert!(wanted(&args(&["--setup"]), Some(Path::new("/d/slam"))));
    assert!(!wanted(
        &args(&["a.osz"]),
        Some(Path::new("/d/SLAM-Setup.exe"))
    ));
}

#[test]
fn an_update_replaces_the_game_and_leaves_the_rest() {
    let temp = Temp::new("update");
    let folder = temp.0.join("My Games/SLAM");
    put(&temp.payload("1", b"old"), &folder).unwrap();
    fs::write(folder.join("mine.txt"), b"mine").unwrap();
    let record = put(&temp.payload("2", b"new"), &folder).unwrap();
    assert_eq!(record.version, "2");
    assert_eq!(Record::read(&folder).unwrap(), record);
    assert_eq!(fs::read(folder.join(EXE)).unwrap(), b"new");
    // Nothing half-made is left, and what is not ours outlives the game.
    assert_eq!(names(&folder).len(), 3);
    assert!(!remove(&folder).unwrap());
    assert_eq!(names(&folder), ["mine.txt"]);
}

#[test]
fn a_file_the_new_version_lacks_goes() {
    let temp = Temp::new("stale");
    let folder = temp.0.join("app");
    let mut old = temp.payload("1", b"old");
    let extra = temp.0.join("extra");
    fs::write(&extra, b"extra").unwrap();
    old.files.push(("extra.dll".to_owned(), extra));
    put(&old, &folder).unwrap();
    assert!(folder.join("extra.dll").exists());
    let record = put(&temp.payload("2", b"new"), &folder).unwrap();
    assert!(!folder.join("extra.dll").exists());
    assert_eq!(record.files, [EXE]);
}

#[test]
fn a_cancelled_update_changes_nothing() {
    let temp = Temp::new("cancel");
    let folder = temp.0.join("app");
    put(&temp.payload("1", b"old"), &folder).unwrap();
    let before = names(&folder);
    let cancel = AtomicBool::new(true);
    let new = temp.payload("2", b"new");
    let e = install(&new, &folder, Links::default(), &cancel, &|_| {}).unwrap_err();
    assert!(is_cancel(&e));
    assert_eq!(names(&folder), before);
    assert_eq!(fs::read(folder.join(EXE)).unwrap(), b"old");
    assert_eq!(Record::read(&folder).unwrap().version, "1");
    // A first install leaves no folder behind either.
    let fresh = temp.0.join("a/b/c");
    install(&new, &fresh, Links::default(), &cancel, &|_| {}).unwrap_err();
    assert!(!temp.0.join("a").exists());
}

#[test]
fn a_game_put_there_by_hand_is_not_touched() {
    let temp = Temp::new("taken");
    fs::write(temp.0.join(EXE), b"by hand").unwrap();
    assert_eq!(check(&temp.0, 1), Err(Refusal::Taken));
    put(&temp.payload("1", b"new"), &temp.0).unwrap_err();
    assert_eq!(fs::read(temp.0.join(EXE)).unwrap(), b"by hand");
    remove(&temp.0).unwrap_err();
    assert!(temp.0.join(EXE).exists());
}

#[test]
fn an_install_conflict_names_the_file_in_the_selected_language() {
    let temp = Temp::new("conflict");
    let folder = temp.0.join("app");
    fs::create_dir(&folder).unwrap();
    let name = "custom.dat";
    fs::write(folder.join(name), b"old").unwrap();
    let mut payload = temp.payload("1", b"new");
    payload
        .files
        .push((name.to_owned(), payload.files[0].1.clone()));
    let failure = crate::failure::Failure::from(put(&payload, &folder).unwrap_err());
    let loc = slam_ui::i18n::Localizer::builtin().unwrap();
    loc.set_language("zh-CN").unwrap();
    let message = failure.render(&loc);
    assert!(
        message.contains(name) && message.contains("无法覆盖"),
        "{message}"
    );
    assert_eq!(fs::read(folder.join(name)).unwrap(), b"old");
}

#[test]
fn a_record_cannot_lead_out_of_its_folder() {
    let temp = Temp::new("escape");
    let folder = temp.0.join("app");
    fs::create_dir(&folder).unwrap();
    fs::write(temp.0.join("precious"), b"x").unwrap();
    for name in ["../precious", "/etc/passwd", "a/b", "..", ".", ""] {
        let record = Record {
            files: vec![name.to_owned()],
            ..Record::default()
        };
        record.write(&folder).unwrap();
        assert_eq!(Record::read(&folder), None, "{name}");
        remove(&folder).unwrap_err();
    }
    assert!(temp.0.join("precious").exists());
}

#[test]
fn folders_are_refused_for_what_is_wrong_with_them() {
    let temp = Temp::new("check");
    assert!(check(&temp.0.join("new/one"), 1).is_ok());
    assert!(!temp.0.join("new").exists());
    assert!(names(&temp.0).is_empty());
    assert_eq!(check(Path::new("SLAM"), 1), Err(Refusal::Relative));
    fs::write(temp.0.join("file"), b"").unwrap();
    assert_eq!(check(&temp.0.join("file/x"), 1), Err(Refusal::NotFolder));
    #[cfg(any(windows, target_os = "linux"))]
    assert_eq!(check(&temp.0, u64::MAX), Err(Refusal::Full));
    assert_eq!(
        check_move(&temp.0, &temp.0.join("inside"), 1),
        Err(Refusal::Same)
    );
    assert_eq!(check_move(&temp.0, &temp.0, 1), Err(Refusal::Same));
}

#[cfg(unix)]
#[test]
fn a_folder_without_the_right_to_write_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let temp = Temp::new("read-only");
    let locked = temp.0.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    // Root writes anywhere.
    if fs::write(locked.join("x"), b"").is_err() {
        assert_eq!(check(&locked.join("SLAM"), 1), Err(Refusal::ReadOnly));
    }
}

#[test]
fn the_list_of_copies_keeps_the_last_first() {
    let temp = Temp::new("list");
    let config = temp.0.join("config");
    assert!(installed(&config).is_empty());
    let (a, b) = (temp.0.join("a"), temp.0.join("b"));
    for folder in [&a, &b] {
        put(&temp.payload("1", b"game"), folder).unwrap();
        note(&config, Some(folder), None).unwrap();
    }
    let folders = || -> Vec<PathBuf> { installed(&config).into_iter().map(|i| i.folder).collect() };
    assert_eq!(folders(), [b.clone(), a.clone()]);
    note(&config, Some(&a), None).unwrap();
    assert_eq!(folders(), [a.clone(), b.clone()]);
    note(&config, None, Some(&a)).unwrap();
    assert_eq!(folders(), [b]);
}

#[test]
fn the_record_follows_an_update_from_the_game() {
    let temp = Temp::new("version");
    let folder = temp.0.join("app");
    put(&temp.payload("0.0.1", b"game"), &folder).unwrap();
    refresh_version(&folder.join("another"));
    assert_eq!(Record::read(&folder).unwrap().version, "0.0.1");
    refresh_version(&folder.join(EXE));
    let version = Record::read(&folder).unwrap().version;
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
}

#[test]
fn deleting_the_data_leaves_what_the_game_did_not_make() {
    let temp = Temp::new("data");
    let dirs = Dirs {
        config: temp.0.join("config"),
        data: temp.0.join("data"),
        portable: false,
    };
    let maps = temp.0.join("maps");
    fs::create_dir_all(&maps).unwrap();
    fs::write(maps.join("map.osu"), b"map").unwrap();
    fs::create_dir_all(dirs.data.join("scores")).unwrap();
    fs::create_dir_all(dirs.data.join("Songs")).unwrap();
    fs::create_dir_all(&dirs.config).unwrap();
    fs::write(dirs.data.join("scores/a.json"), b"12345").unwrap();
    fs::write(dirs.data.join("Songs/b.osz"), b"mine").unwrap();
    fs::write(dirs.config.join("slam.toml"), b"").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&maps, dirs.data.join("skins")).unwrap();
    let size = data::size(&dirs, &dirs);
    assert_eq!(size.files, if cfg!(unix) { 3 } else { 2 });
    data::delete(&dirs, &dirs).unwrap();
    assert_eq!(names(&dirs.data), ["Songs"]);
    assert!(!dirs.config.exists());
    assert!(maps.join("map.osu").exists());
}

#[test]
fn the_answers_reach_the_games_settings() {
    let temp = Temp::new("answers");
    let file = temp.0.join("config/slam.toml");
    crate::settings::saver::write_setup_answers(&file, "ru", 1).unwrap();
    let general = crate::settings::load(&file).settings.general;
    assert_eq!(general.language.as_deref(), Some("ru"));
    assert_eq!(general.legal_accepted, 1);
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::file_assoc::xdg::{self, Runner};
    use crate::setup::links::linux::{Places, apply, desktop_of, follow, forget};

    struct Quiet;
    impl Runner for Quiet {
        fn run(&mut self, _: &str, _: &[&str]) {}
    }

    const ALL: Links = Links {
        menu: true,
        desktop: true,
        command: true,
        discrete_gpu: true,
    };

    fn places(temp: &Temp) -> Places {
        let desktop = temp.0.join("Рабочий стол");
        fs::create_dir_all(&desktop).unwrap();
        Places {
            data: temp.0.join("share"),
            desktop: Some(desktop),
            bin: Some(temp.0.join("bin")),
            fuse: true,
        }
    }

    fn entry(places: &Places) -> String {
        fs::read_to_string(places.data.join("applications/slam.desktop")).unwrap()
    }

    #[test]
    fn shortcuts_are_made_moved_and_forgotten() {
        let temp = Temp::new("links");
        let places = places(&temp);
        let (old, new) = (temp.0.join("a b").join(EXE), temp.0.join("c").join(EXE));
        apply(&places, &old, ALL, &mut Quiet).unwrap();
        assert!(entry(&places).contains("a b/SLAM.AppImage\" %F"));
        assert!(entry(&places).contains("PrefersNonDefaultGPU=true"));
        assert!(!entry(&places).contains("MimeType="));
        let command = places.bin.as_ref().unwrap().join("slam");
        assert_eq!(fs::read_link(&command).unwrap(), old);

        follow(&places, &old, &new, ALL, &mut Quiet).unwrap();
        assert!(entry(&places).contains("/c/SLAM.AppImage\" %F"));
        assert_eq!(fs::read_link(&command).unwrap(), new);

        // The old copy is not what they start any more.
        forget(&places, &old, &mut Quiet).unwrap();
        assert!(command.is_symlink());
        assert!(entry(&places).contains("/c/"));
        forget(&places, &new, &mut Quiet).unwrap();
        assert!(!command.is_symlink());
        assert!(!places.data.join("applications/slam.desktop").exists());
        assert!(names(places.desktop.as_ref().unwrap()).is_empty());
    }

    #[test]
    fn the_menu_entry_and_the_associations_share_a_file() {
        let temp = Temp::new("share");
        let places = places(&temp);
        let exe = temp.0.join(EXE);
        let menu = Links {
            menu: true,
            ..Links::default()
        };
        apply(&places, &exe, menu, &mut Quiet).unwrap();
        xdg::register_in(&places.data, &exe, &mut Quiet).unwrap();
        assert!(xdg::is_current_in(&places.data, &exe));
        assert!(entry(&places).contains("MimeType="));
        // Turned off in the game, the shortcut stays.
        xdg::unregister_in(&places.data, &mut Quiet).unwrap();
        assert!(!entry(&places).contains("MimeType="));
        assert!(
            places
                .data
                .join("icons/hicolor/256x256/apps/slam.png")
                .exists()
        );
        // And the other way round.
        xdg::register_in(&places.data, &exe, &mut Quiet).unwrap();
        apply(&places, &exe, Links::default(), &mut Quiet).unwrap();
        assert!(xdg::is_current_in(&places.data, &exe));
        forget(&places, &exe, &mut Quiet).unwrap();
        assert!(!places.data.join("mime/packages/slam.xml").exists());
    }

    #[test]
    fn an_old_icon_cache_does_not_hide_the_icon() {
        let temp = Temp::new("icon-cache");
        let places = places(&temp);
        let icons = places.data.join("icons/hicolor");
        // The folders are there already, as on a desktop in use.
        fs::create_dir_all(icons.join("256x256/apps")).unwrap();
        let cache = icons.join("icon-theme.cache");
        fs::write(&cache, b"").unwrap();
        let time = |path: &Path| fs::metadata(path).unwrap().modified().unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
        for path in [&cache, &icons] {
            fs::File::open(path).unwrap().set_modified(old).unwrap();
        }
        for links in [ALL, Links::default()] {
            apply(&places, &temp.0.join(EXE), links, &mut Quiet).unwrap();
            assert!(time(&icons) > time(&cache));
            fs::File::open(&icons).unwrap().set_modified(old).unwrap();
        }
    }

    #[test]
    fn without_fuse_the_shortcut_has_the_game_unpack_itself() {
        let temp = Temp::new("no-fuse");
        let mut places = places(&temp);
        places.fuse = false;
        let exe = temp.0.join(EXE);
        let menu = Links {
            menu: true,
            ..Links::default()
        };
        apply(&places, &exe, menu, &mut Quiet).unwrap();
        let exec = format!(
            "Exec=env APPIMAGE_EXTRACT_AND_RUN=1 \"{}\" %F",
            exe.display()
        );
        assert!(entry(&places).lines().any(|line| line == exec));
        // Opening files does not take that away, and it is still known as ours.
        xdg::register_in(&places.data, &exe, &mut Quiet).unwrap();
        assert!(entry(&places).lines().any(|line| line == exec));
        assert!(xdg::is_current_in(&places.data, &exe));
        forget(&places, &exe, &mut Quiet).unwrap();
        assert!(!places.data.join("applications/slam.desktop").exists());
    }

    #[test]
    fn another_programs_shortcuts_stay() {
        let temp = Temp::new("foreign");
        let places = places(&temp);
        let desktop = places.desktop.as_ref().unwrap().join("slam.desktop");
        let command = places.bin.as_ref().unwrap().join("slam");
        fs::create_dir_all(places.bin.as_ref().unwrap()).unwrap();
        fs::write(&desktop, b"[Desktop Entry]\nExec=other\n").unwrap();
        fs::write(&command, b"#!/bin/sh\n").unwrap();
        apply(&places, &temp.0.join(EXE), ALL, &mut Quiet).unwrap_err();
        forget(&places, &temp.0.join(EXE), &mut Quiet).unwrap();
        assert!(fs::read_to_string(&desktop).unwrap().contains("other"));
        assert!(command.is_file());
    }

    #[test]
    fn a_menu_entry_made_by_hand_stays_and_a_link_is_not_written_through() {
        let temp = Temp::new("by-hand");
        let places = places(&temp);
        let exe = temp.0.join(EXE);
        let menu = places.data.join("applications/slam.desktop");
        fs::create_dir_all(menu.parent().unwrap()).unwrap();
        let own = "[Desktop Entry]\nName=SLAM\nExec=env X=1 slam\n";
        fs::write(&menu, own).unwrap();
        let only_menu = Links {
            menu: true,
            ..Links::default()
        };
        apply(&places, &exe, only_menu, &mut Quiet).unwrap_err();
        assert_eq!(fs::read_to_string(&menu).unwrap(), own);
        fs::remove_file(&menu).unwrap();

        // The desktop's shortcut is a link to the menu entry that opens files.
        apply(&places, &exe, only_menu, &mut Quiet).unwrap();
        xdg::register_in(&places.data, &exe, &mut Quiet).unwrap();
        let shortcut = places.desktop.as_ref().unwrap().join("slam.desktop");
        std::os::unix::fs::symlink(&menu, &shortcut).unwrap();
        apply(&places, &exe, ALL, &mut Quiet).unwrap();
        assert!(entry(&places).contains("MimeType="));
        assert!(!shortcut.is_symlink());
    }

    #[test]
    fn the_desktops_folder_is_the_players() {
        let home = Path::new("/home/p");
        let of = |text: &str| desktop_of(text, home);
        assert_eq!(
            of("# x\nXDG_DESKTOP_DIR=\"$HOME/Рабочий стол\"\n"),
            Some(PathBuf::from("/home/p/Рабочий стол"))
        );
        assert_eq!(of("XDG_DESKTOP_DIR=\"/d\""), Some(PathBuf::from("/d")));
        assert_eq!(of("XDG_MUSIC_DIR=\"/m\""), None);
    }
}

#[test]
fn a_file_that_cannot_be_put_in_place_leaves_the_old_list() {
    let temp = Temp::new("rename");
    let folder = temp.0.join("app");
    put(&temp.payload("1", b"old"), &folder).unwrap();
    // A folder in the file's place cannot be renamed over.
    fs::remove_file(folder.join(EXE)).unwrap();
    fs::create_dir_all(folder.join(EXE).join("x")).unwrap();
    put(&temp.payload("2", b"new"), &folder).unwrap_err();
    assert_eq!(Record::read(&folder).unwrap().version, "1");
    assert_eq!(names(&folder).len(), 2);
}

#[test]
fn the_installer_knows_when_it_is_the_installed_game_itself() {
    let game = Installed {
        folder: PathBuf::from("/games/SLAM"),
        record: Record::default(),
    };
    let installed = [game];
    assert!(runs_from(&Path::new("/games/SLAM").join(EXE), &installed));
    // Its own file elsewhere, or another file in the game's folder.
    assert!(!runs_from(
        Path::new("/downloads/SLAM-Setup.exe"),
        &installed
    ));
    assert!(!runs_from(
        &Path::new("/games/SLAM").join("SLAM-Setup.exe"),
        &installed
    ));
    assert!(!runs_from(&Path::new("/games/SLAM").join(EXE), &[]));
}

/// On Windows' own disk: a folder the player may not write to is refused before anything is
/// copied, and names with spaces, Cyrillic or longer than the old 260 characters install.
#[cfg(windows)]
#[test]
fn windows_folders_are_checked_and_long_or_cyrillic_ones_install() {
    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap();
    // A standard user cannot write there; an administrator's test run can.
    let admin = check(&program_files, 0).is_ok();
    if !admin {
        assert_eq!(
            check(&program_files.join("SLAM"), 1),
            Err(Refusal::ReadOnly)
        );
    }
    assert_eq!(check(Path::new("relative"), 0), Err(Refusal::Relative));
    let root = std::env::temp_dir().join(format!("slam-win-paths-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut long = root.join("Игры с пробелом");
    while long.as_os_str().len() < 300 {
        long.push("очень длинная папка");
    }
    let source = root.join("SLAM-Setup.exe");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(&source, b"the game").unwrap();
    let payload = Payload {
        version: "1".into(),
        files: vec![(EXE.to_owned(), source)],
    };
    assert!(check(&long, 0).is_ok());
    install(
        &payload,
        &long,
        Links::default(),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(std::fs::read(long.join(EXE)).unwrap(), b"the game");
    remove(&long).unwrap();
    assert!(!long.join(EXE).exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn only_the_installers_own_temporary_folders_are_taken_away() {
    assert!(is_temp_name("slam-setup-4242"));
    // A download, a folder of another program, or the prefix alone.
    assert!(!is_temp_name("SLAM-Setup-1.0.exe"));
    assert!(!is_temp_name("slam-setup-backup"));
    assert!(!is_temp_name("slam-setup-"));
}
