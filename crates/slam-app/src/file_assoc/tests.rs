use std::path::{Path, PathBuf};

use super::*;
use crate::import::{Kind, classify};

#[test]
fn the_table_matches_what_the_import_classifies() {
    let mut kinds = Vec::new();
    for kind in KINDS {
        for ext in kind.extensions {
            let found = classify(Path::new(&format!("file.{ext}")))
                .unwrap_or_else(|| panic!("{ext} is not imported"));
            kinds.push(found);
        }
    }
    for wanted in [
        Kind::Beatmap,
        Kind::Skin,
        Kind::Replay,
        Kind::HudLayout,
        Kind::ResultsLayout,
    ] {
        assert!(kinds.contains(&wanted), "{wanted:?} has no extension");
    }
    // The extensions are lowercase and unique.
    let all: Vec<&str> = KINDS
        .iter()
        .flat_map(|k| k.extensions.iter().copied())
        .collect();
    for (i, ext) in all.iter().enumerate() {
        assert_eq!(*ext, ext.to_ascii_lowercase());
        assert!(!all[..i].contains(ext), "{ext} twice");
    }
    assert_eq!(
        KINDS[3].extensions,
        &[crate::hud_layouts::package::EXTENSION]
    );
    assert_eq!(
        KINDS[4].extensions,
        &[crate::hud_layouts::package::RESULTS_EXTENSION]
    );
    assert!(KINDS[3].own_extension() && KINDS[4].own_extension());
    assert!(!KINDS[0].own_extension());
}

fn value<'a>(entries: &'a [RegEntry], key: &str, name: Option<&str>) -> Option<&'a str> {
    entries
        .iter()
        .find(|e| e.key == key && e.name.as_deref() == name)
        .map(|e| e.data.as_str())
}

#[test]
fn the_windows_entries_quote_a_path_with_spaces() {
    let exe = Path::new(r"C:\Games\My SLAM\slam.exe");
    let entries = windows_entries_for(exe, "en");
    assert_eq!(
        value(&entries, "SLAM.osk\\shell\\open\\command", None),
        Some(r#""C:\Games\My SLAM\slam.exe" "%1""#)
    );
    assert_eq!(
        value(&entries, "SLAM.osk\\DefaultIcon", None),
        Some(r#""C:\Games\My SLAM\slam.exe",0"#)
    );
    assert_eq!(value(&entries, "SLAM.osk", None), Some("osu! skin archive"));
    assert_eq!(value(&entries, ".osk", None), Some("SLAM.osk"));
    assert_eq!(
        value(&entries, ".osk\\OpenWithProgids", Some("SLAM.osk")),
        Some("")
    );
}

#[test]
fn localised_file_types_preserve_prog_ids_extensions_and_commands() {
    let exe = Path::new("slam.exe");
    let en = windows_entries_for(exe, "en");
    for language in ["ru", "zh-CN"] {
        let entries = windows_entries_for(exe, language);
        assert_eq!(entries.len(), en.len());
        for (original, translated) in en.iter().zip(&entries) {
            if KINDS.iter().any(|kind| kind.prog_id() == original.key) {
                assert_eq!(translated.key, original.key);
                assert_ne!(translated.data, original.data);
                assert!(mime_xml().contains(&translated.data));
            } else {
                assert_eq!(original, translated);
            }
        }
    }
}

#[test]
fn osz_and_olz_share_one_prog_id() {
    let entries = windows_entries(Path::new("slam.exe"));
    for ext in ["osz", "olz"] {
        assert_eq!(value(&entries, &format!(".{ext}"), None), Some("SLAM.osz"));
        assert_eq!(
            value(
                &entries,
                &format!(".{ext}\\OpenWithProgids"),
                Some("SLAM.osz")
            ),
            Some("")
        );
    }
    assert!(entries.iter().all(|e| e.key != "SLAM.olz"));
    for prog in [
        "SLAM.osk",
        "SLAM.osz",
        "SLAM.osr",
        "SLAM.slamhud",
        "SLAM.slamresults",
    ] {
        assert!(value(&entries, prog, None).is_some(), "{prog}");
    }
    // Five ProgIDs of three keys, six extensions of two entries.
    assert_eq!(entries.len(), 5 * 3 + 6 * 2);
}

#[test]
fn the_mime_xml_has_every_type_and_glob() {
    let xml = mime_xml();
    for kind in KINDS {
        assert!(xml.contains(&format!("<mime-type type=\"{}\">", kind.mime)));
        for ext in kind.extensions {
            assert!(xml.contains(&format!("<glob pattern=\"*.{ext}\" weight=\"60\"/>")));
        }
    }
    assert_eq!(
        xml.matches("sub-class-of type=\"application/zip\"").count(),
        4
    );
    let replay = xml
        .split("<mime-type")
        .find(|t| t.contains("x-osu-replay"))
        .unwrap();
    assert!(!replay.contains("sub-class-of"));
}

#[test]
fn the_packaged_mime_file_is_the_generated_one() {
    assert_eq!(
        include_str!("../../../../packaging/linux/slam-mime.xml"),
        mime_xml()
    );
}

#[test]
fn the_packaged_desktop_file_is_the_generated_one_with_a_bare_exec() {
    assert_eq!(
        include_str!("../../../../packaging/linux/slam.desktop"),
        desktop_entry_with_exec("slam %F")
    );
}

#[test]
fn the_desktop_exec_is_quoted_by_the_specification() {
    assert_eq!(
        desktop_exec_argument("/opt/slam/slam"),
        "\"/opt/slam/slam\""
    );
    assert_eq!(
        desktop_exec_argument("/my games/slam"),
        "\"/my games/slam\""
    );
    // Reserved characters get a backslash, which the file's escaping doubles.
    assert_eq!(desktop_exec_argument("/a\"b"), "\"/a\\\\\"b\"");
    assert_eq!(desktop_exec_argument("/a$b`c"), "\"/a\\\\$b\\\\`c\"");
    assert_eq!(desktop_exec_argument("/a\\b"), "\"/a\\\\\\\\b\"");
    assert_eq!(desktop_exec_argument("/100%"), "\"/100%%\"");
    let entry = desktop_entry(Path::new("/my games/slam"));
    assert!(entry.contains("\nExec=\"/my games/slam\" %F\n"), "{entry}");
    assert!(entry.contains("\nMimeType=application/x-osu-skin-archive;"));
    assert!(
        entry.ends_with("application/x-slam-hud-layout;application/x-slam-results-layout;\n"),
        "{entry}"
    );
}

#[test]
fn the_executable_is_the_appimage_inside_one() {
    let current = Some(PathBuf::from("/tmp/.mount_x/usr/bin/slam"));
    let var = |value: Option<&'static str>| {
        move |name: &str| {
            assert_eq!(name, "APPIMAGE");
            value.map(std::ffi::OsString::from)
        }
    };
    assert_eq!(
        exe_path_with(var(Some("/home/p/SLAM.AppImage")), current.clone()),
        Some(PathBuf::from("/home/p/SLAM.AppImage"))
    );
    assert_eq!(exe_path_with(var(Some("")), current.clone()), current);
    assert_eq!(exe_path_with(var(None), current.clone()), current);
    assert_eq!(exe_path_with(var(None), None), None);
}

#[test]
fn the_link_runs_jobs_off_the_calling_thread() {
    let link = FileAssocLink::spawn_with(Box::new(|job| match job {
        Job::Register => Outcome::Registered,
        Job::Unregister => Outcome::Failed(crate::failure::Failure::new("error-write-access")),
        Job::SelfHeal => Outcome::Current,
    }))
    .unwrap();
    for job in [Job::Register, Job::Unregister, Job::SelfHeal] {
        link.send(job);
    }
    let mut got = Vec::new();
    while got.len() < 3 {
        match link.poll() {
            Some(outcome) => got.push(outcome),
            None => std::thread::sleep(std::time::Duration::from_millis(2)),
        }
    }
    assert_eq!(
        got,
        [
            Outcome::Registered,
            Outcome::Failed(crate::failure::Failure::new("error-write-access")),
            Outcome::Current
        ]
    );
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::super::xdg::{self, Runner};
    use super::super::{mime_types, mime_xml};

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let dir =
                std::env::temp_dir().join(format!("slam-file-assoc-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Default)]
    struct Recorder(Vec<String>);

    impl Runner for Recorder {
        fn run(&mut self, program: &str, args: &[&str]) {
            self.0.push(format!("{program} {}", args.join(" ")));
        }
    }

    #[test]
    fn registering_writes_the_files_and_unregistering_removes_them() {
        let temp = Temp::new("round-trip");
        let data = temp.0.join("share");
        let exe = Path::new("/home/p/My Games/SLAM.AppImage");
        assert!(!xdg::is_current_in(&data, exe));

        let mut runner = Recorder::default();
        xdg::register_in(&data, exe, &mut runner).unwrap();
        assert_eq!(
            fs::read_to_string(data.join("mime/packages/slam.xml")).unwrap(),
            mime_xml()
        );
        let desktop = fs::read_to_string(data.join("applications/slam.desktop")).unwrap();
        assert!(desktop.contains("Exec=\"/home/p/My Games/SLAM.AppImage\" %F"));
        assert!(data.join("icons/hicolor/256x256/apps/slam.png").is_file());
        assert!(xdg::is_current_in(&data, exe));
        assert!(!xdg::is_current_in(&data, Path::new("/elsewhere/slam")));
        assert_eq!(runner.0.len(), 3);
        assert!(runner.0[0].starts_with("update-mime-database "));
        assert!(runner.0[1].starts_with("update-desktop-database "));
        assert_eq!(
            runner.0[2],
            format!("xdg-mime default slam.desktop {}", mime_types().join(" "))
        );

        // A moved executable is not current; writing again makes it so.
        let moved = Path::new("/home/p/SLAM-2.AppImage");
        assert!(!xdg::is_current_in(&data, moved));
        xdg::register_in(&data, moved, &mut Recorder::default()).unwrap();
        assert!(xdg::is_current_in(&data, moved));

        let mut runner = Recorder::default();
        xdg::unregister_in(&data, &mut runner).unwrap();
        assert!(!data.join("mime/packages/slam.xml").exists());
        assert!(!data.join("applications/slam.desktop").exists());
        assert!(!data.join("icons/hicolor/256x256/apps/slam.png").exists());
        assert!(!xdg::is_current_in(&data, moved));
        assert_eq!(runner.0.len(), 2);
        // Nothing to remove is fine.
        xdg::unregister_in(&data, &mut Recorder::default()).unwrap();
    }

    #[test]
    fn the_data_home_follows_the_xdg_rules() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| std::ffi::OsString::from(v))
            }
        };
        assert_eq!(
            xdg::data_home_from(env(&[("XDG_DATA_HOME", "/x"), ("HOME", "/h")])),
            Some(PathBuf::from("/x"))
        );
        assert_eq!(
            xdg::data_home_from(env(&[("XDG_DATA_HOME", "rel"), ("HOME", "/h")])),
            Some(PathBuf::from("/h/.local/share"))
        );
        assert_eq!(
            xdg::data_home_from(env(&[("HOME", "/h")])),
            Some(PathBuf::from("/h/.local/share"))
        );
        assert_eq!(xdg::data_home_from(env(&[])), None);
    }
}

fn state(default: Option<&str>, progids: &[&str]) -> ExtState {
    ExtState {
        default: default.map(str::to_owned),
        values: default.map(|_| String::new()).into_iter().collect(),
        subkeys: vec!["OpenWithProgids".to_owned()],
        progids: progids.iter().map(|s| (*s).to_owned()).collect(),
        progid_subkeys: Vec::new(),
        readable: true,
    }
}

#[test]
fn nothing_is_deleted_whole_when_the_key_is_not_known_to_be_ours() {
    let only_values = |plan: Vec<RemoveStep>| {
        assert!(plan.iter().all(|s| matches!(s, RemoveStep::Value { .. })));
    };
    // A default of another type reads as none, but it is there.
    let s = state(None, &["SLAM.slamhud"]);
    let s = ExtState {
        values: vec![String::new()],
        ..s
    };
    only_values(removal_plan("SLAM.slamhud", "slamhud", true, &s));
    // A key that could not be read whole.
    let s = ExtState {
        readable: false,
        ..state(None, &["SLAM.slamhud"])
    };
    only_values(removal_plan("SLAM.slamhud", "slamhud", true, &s));
    // A subkey of OpenWithProgids.
    let s = ExtState {
        progid_subkeys: vec!["x".to_owned()],
        ..state(None, &["SLAM.slamhud"])
    };
    only_values(removal_plan("SLAM.slamhud", "slamhud", true, &s));
    // Our ProgID in another case is still ours.
    let s = state(Some("slam.SlamHud"), &["slam.slamhud"]);
    assert!(matches!(
        removal_plan("SLAM.slamhud", "slamhud", true, &s)[..],
        [RemoveStep::Tree { .. }]
    ));
}

#[test]
fn our_own_extension_goes_whole_when_nothing_else_is_in_it() {
    let tree = vec![RemoveStep::Tree {
        key: ".slamhud".to_owned(),
    }];
    for default in [None, Some(""), Some("SLAM.slamhud")] {
        let s = state(default, &["SLAM.slamhud"]);
        assert_eq!(removal_plan("SLAM.slamhud", "slamhud", true, &s), tree);
    }
}

#[test]
fn our_own_extension_stays_when_someone_else_uses_it() {
    let value = RemoveStep::Value {
        key: ".slamhud\\OpenWithProgids".to_owned(),
        name: Some("SLAM.slamhud".to_owned()),
    };
    let s = state(Some("Other.hud"), &["SLAM.slamhud"]);
    assert_eq!(
        removal_plan("SLAM.slamhud", "slamhud", true, &s),
        vec![value.clone()]
    );
    let s = state(None, &["SLAM.slamhud", "Other.hud"]);
    assert_eq!(
        removal_plan("SLAM.slamhud", "slamhud", true, &s),
        vec![value.clone()]
    );
    let mut s = state(None, &["SLAM.slamhud"]);
    s.subkeys.push("Other".to_owned());
    assert_eq!(
        removal_plan("SLAM.slamhud", "slamhud", true, &s),
        vec![value]
    );
}

#[test]
fn shared_extensions_only_lose_our_values() {
    let s = state(Some("SLAM.osz"), &["SLAM.osz"]);
    let plan = removal_plan("SLAM.osz", "osz", false, &s);
    assert_eq!(plan.len(), 2);
    assert!(plan.iter().all(|s| matches!(s, RemoveStep::Value { .. })));
    let s = state(Some("osu.osz"), &["SLAM.osz"]);
    assert_eq!(removal_plan("SLAM.osz", "osz", false, &s).len(), 1);
}
