use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

fn temp_dir() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "slam-skin-export-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn ini_keys_are_set_replaced_and_removed() {
    let text = "[General]\nName: Base\nCursorRotate: 1\n\n[Colours]\nCombo1: 1,2,3\n";
    let set = set_ini(text, "General", "CursorRotate", Some("0"));
    assert_eq!(
        set,
        "[General]\nName: Base\nCursorRotate: 0\n\n[Colours]\nCombo1: 1,2,3\n"
    );
    let added = set_ini(text, "General", "CursorCentre", Some("1"));
    assert_eq!(
        added,
        "[General]\nName: Base\nCursorRotate: 1\nCursorCentre: 1\n\n[Colours]\nCombo1: 1,2,3\n"
    );
    let removed = set_ini(text, "General", "cursorrotate", None);
    assert_eq!(
        removed,
        "[General]\nName: Base\n\n[Colours]\nCombo1: 1,2,3\n"
    );
    let section = set_ini(text, "Fonts", "ScorePrefix", Some("fonts\\score"));
    assert!(section.ends_with("Combo1: 1,2,3\n\n[Fonts]\nScorePrefix: fonts\\score\n"));
    assert_eq!(set_ini("", "Fonts", "ScorePrefix", None), "\n");
}

#[test]
fn free_names_count_up() {
    let root = temp_dir();
    assert_eq!(free_name(&root, "Mine"), "Mine");
    std::fs::create_dir_all(root.join("Mine")).unwrap();
    std::fs::create_dir_all(root.join("Mine (2)")).unwrap();
    assert_eq!(free_name(&root, "Mine"), "Mine (3)");
}

#[test]
fn a_preset_is_saved_as_its_base_with_the_replaced_elements() {
    let root = temp_dir();
    let skins = root.join("Skins");
    write(
        &skins.join("Base"),
        &[
            ("skin.ini", "[General]\nName: Base\nCursorRotate: 1\n"),
            ("cursor.png", "base cursor"),
            ("cursor@2x.png", "base cursor hd"),
            ("hitcircle.png", "base circle"),
            ("score-0.png", "base zero"),
        ],
    );
    write(
        &skins.join("Other"),
        &[
            (
                "skin.ini",
                "[General]\nCursorRotate: 0\nCursorCentre: 1\n[Fonts]\nScorePrefix: digits/s\n",
            ),
            ("cursor.png", "other cursor"),
            ("digits/s-0.png", "other zero"),
        ],
    );
    let files = root.join("files");
    write(&files, &[("hitcircle.png", "own circle")]);
    let default = root.join("default");
    write(
        &default,
        &[("cursormiddle.png", "default middle"), ("cursor.png", "d")],
    );
    let mut profile = SkinProfile {
        base: Some("Base".into()),
        ..SkinProfile::default()
    };
    profile.set_source("cursor", Some(ElementSource::Skin("Other".into())));
    profile.set_source("hitcircle", Some(ElementSource::Files));
    profile.set_source("score-font", Some(ElementSource::Skin("Other".into())));
    let dirs = ExportDirs {
        skins_root: &skins,
        files_dir: &files,
        default_dir: &default,
    };
    let folder = export(&profile, "Mine", &dirs).unwrap();
    assert_eq!(folder, "Mine");
    let out = skins.join("Mine");
    assert_eq!(read(out.join("cursor.png")), "other cursor");
    assert!(
        !out.join("cursor@2x.png").exists(),
        "the base's file of a replaced element goes"
    );
    assert_eq!(read(out.join("hitcircle.png")), "own circle");
    assert_eq!(read(out.join("digits/s-0.png")), "other zero");
    assert!(!out.join("score-0.png").exists());
    let ini = read(out.join("skin.ini"));
    assert!(ini.contains("Name: Mine"), "{ini}");
    assert!(ini.contains("CursorRotate: 0"), "{ini}");
    assert!(ini.contains("CursorCentre: 1"), "{ini}");
    assert!(ini.contains("[Fonts]\nScorePrefix: digits/s"), "{ini}");
    // The base itself is untouched, and a second save gets a new name.
    assert_eq!(read(skins.join("Base").join("cursor.png")), "base cursor");
    assert_eq!(export(&profile, "Mine", &dirs).unwrap(), "Mine (2)");
}

#[test]
fn a_copied_skin_keeps_its_ini_but_for_the_name() {
    let dir = temp_dir();
    // Shift-JIS bytes are not UTF-8.
    let old = b"[General]\r\nName: \x83X\r\nAuthor: \x83L\r\nVersion: 2.5\r\n";
    let from = dir.join("Old");
    fs::create_dir_all(&from).unwrap();
    fs::write(from.join("Skin.INI"), old).unwrap();
    let copy = copy_skin(&from, &dir, "Новый").unwrap();
    let names: Vec<_> = fs::read_dir(&copy).unwrap().flatten().collect();
    assert_eq!(names.len(), 1);
    let new = fs::read(copy.join("Skin.INI")).unwrap();
    let has = |part: &[u8]| new.windows(part.len()).any(|w| w == part);
    assert!(has(b"Author: \x83L") && has(b"Version: 2.5"));
    assert!(has("Name: Новый".as_bytes()) && !has(b"Name: \x83X"));
    assert_eq!(fs::read(from.join("Skin.INI")).unwrap(), old);

    // Without the file a skin is of the latest version, and stays so.
    let bare = dir.join("Bare");
    fs::create_dir_all(&bare).unwrap();
    let copy = copy_skin(&bare, &dir, "Bare 2").unwrap();
    assert!(read(copy.join("skin.ini")).contains("Version: latest"));
    let taken = copy_skin(&bare, &dir, "Bare 2").unwrap_err();
    assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
    fs::remove_dir_all(dir).unwrap();
}
