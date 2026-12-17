use super::*;
use crate::shell::queue::tests_support::library;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("slam-playlists-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn map(md5: &str, path: &str) -> MapRef {
    MapRef {
        md5: Some(md5).filter(|h| !h.is_empty()).map(Into::into),
        path: path.into(),
    }
}

#[test]
fn json_round_trip_in_the_documented_shape() {
    let dir = scratch("round-trip");
    let path = dir.join(FILE_NAME);
    let mut playlists = Playlists::load(path.clone());
    assert!(playlists.list().is_empty());
    let one = playlists
        .create("Favourites", vec![map("aa", "set 1/a.osu")])
        .unwrap();
    assert!(playlists.add_map(one, map("bb", "set 2/b.osu")));
    let (saved_to, bytes) = playlists.take_save().unwrap();
    assert_eq!(saved_to, path);
    assert!(playlists.take_save().is_none());
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["version"], 1);
    assert_eq!(value["playlists"][0]["name"], "Favourites");
    assert_eq!(value["playlists"][0]["maps"][1]["md5"], "bb");
    assert_eq!(value["playlists"][0]["maps"][1]["path"], "set 2/b.osu");
    crate::atomic_file::write(&path, &bytes).unwrap();
    let loaded = Playlists::load(path);
    assert_eq!(loaded.list(), playlists.list());
}

#[test]
fn a_missing_file_is_no_playlists() {
    let dir = scratch("missing");
    let playlists = Playlists::load(dir.join(FILE_NAME));
    assert!(playlists.list().is_empty());
    assert!(!playlists.is_dirty());
}

#[test]
fn an_unknown_version_is_not_taken_and_not_overwritten() {
    let dir = scratch("version");
    let path = dir.join(FILE_NAME);
    let text = r#"{"version":2,"playlists":[{"name":"x","maps":[]}]}"#;
    std::fs::write(&path, text).unwrap();
    assert_eq!(parse(text), Err(LoadError::UnknownVersion(2)));
    let mut playlists = Playlists::load(path.clone());
    assert!(playlists.list().is_empty());
    // Nothing is written until the player changes something; the file stays, with a copy.
    assert!(playlists.take_save().is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    let backup = dir.join(format!("{FILE_NAME}.bak"));
    assert_eq!(std::fs::read_to_string(backup).unwrap(), text);
    playlists.create("New", Vec::new());
    assert!(playlists.take_save().is_some());
}

#[test]
fn a_broken_file_is_kept_until_the_player_changes_something() {
    let dir = scratch("broken");
    let path = dir.join(FILE_NAME);
    std::fs::write(&path, "{ not json").unwrap();
    let mut playlists = Playlists::load(path.clone());
    assert!(playlists.list().is_empty());
    assert!(playlists.take_save().is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
    assert!(dir.join(format!("{FILE_NAME}.bak")).exists());
}

#[test]
fn names_are_unique_and_never_empty() {
    let mut playlists = Playlists::default();
    playlists.create("Mix", Vec::new());
    playlists.create("Mix", Vec::new());
    playlists.create(" Mix ", Vec::new());
    let names: Vec<_> = playlists.list().iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Mix", "Mix (2)", "Mix (3)"]);
    assert_eq!(playlists.create("  ", Vec::new()), None);
    // Renaming to its own name keeps it; to a taken name numbers it.
    assert!(playlists.rename(1, "Mix (2)"));
    assert_eq!(playlists.get(1).unwrap().name, "Mix (2)");
    assert!(playlists.rename(1, "Mix"));
    assert_eq!(playlists.get(1).unwrap().name, "Mix (2)");
    assert!(playlists.rename(2, "Other"));
    assert!(!playlists.rename(2, ""));
    assert!(!playlists.rename(9, "x"));
}

#[test]
fn maps_are_added_once_and_removed() {
    let mut playlists = Playlists::default();
    let i = playlists.create("A", Vec::new()).unwrap();
    assert!(playlists.add_map(i, map("aa", "s/a.osu")));
    assert!(!playlists.add_map(i, map("aa", "moved/a.osu")));
    assert!(!playlists.add_map(i, map("", "s/a.osu")));
    assert!(playlists.add_map(i, map("bb", "s/b.osu")));
    assert!(playlists.remove_map(i, 0));
    assert!(!playlists.remove_map(i, 5));
    assert_eq!(playlists.get(i).unwrap().maps, [map("bb", "s/b.osu")]);
    assert!(playlists.delete(i));
    assert!(!playlists.delete(i));
}

#[test]
fn resolve_uses_md5_then_path_and_skips_unresolved() {
    let files = library(&[("a", &["1.osu", "2.osu"]), ("b", &["3.osu"])]);
    let maps = [
        // Found by path.
        map("", "b/3.osu"),
        // Moved on disk: the hash finds it.
        map("h2", "old folder/2.osu"),
        // Neither.
        map("zz", "gone/x.osu"),
        // The hash wins over a wrong path.
        map("h1", "b/3.osu"),
    ];
    let mut md5 = Md5Index::new();
    md5.insert("h2".into(), (0, 1));
    md5.insert("h1".into(), (0, 0));
    assert_eq!(resolve(&maps, &files, Some(&md5)), [(1, 0), (0, 1), (0, 0)]);
    // Without a hash index only the paths count.
    assert_eq!(resolve(&maps, &files, None), [(1, 0), (1, 0)]);
}

#[test]
fn map_ref_keeps_the_set_folder_and_file() {
    let r = MapRef::new(
        Path::new("/songs/123 artist - title/diff [Hard].osu"),
        Some("m".into()),
    );
    assert_eq!(r.path, "123 artist - title/diff [Hard].osu");
    assert_eq!(r.md5.as_deref(), Some("m"));
}

#[test]
fn md5_is_optional_in_the_file_and_not_written_when_unknown() {
    let dir = scratch("optional-md5");
    let path = dir.join(FILE_NAME);
    let mut playlists = Playlists::load(path.clone());
    let one = playlists
        .create("P", vec![map("", "set 1/a.osu"), map("cc", "set 2/b.osu")])
        .unwrap();
    assert!(playlists.add_map(one, map("", "set 3/c.osu")));
    let (_, bytes) = playlists.take_save().unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(value["playlists"][0]["maps"][0].get("md5").is_none());
    assert_eq!(value["playlists"][0]["maps"][1]["md5"], "cc");
    crate::atomic_file::write(&path, &bytes).unwrap();
    let loaded = Playlists::load(path);
    assert_eq!(loaded.list(), playlists.list());
    assert_eq!(loaded.list()[0].maps[0].md5, None);
}

#[test]
fn maps_move_so_that_they_end_up_at_the_target_place() {
    let mut playlists = Playlists::default();
    let i = playlists.create("A", Vec::new()).unwrap();
    for name in ["a", "b", "c"] {
        playlists.add_map(i, map("", &format!("s/{name}.osu")));
    }
    let order = |p: &Playlists| {
        p.get(i)
            .unwrap()
            .maps
            .iter()
            .map(|m| m.path.clone())
            .collect::<Vec<_>>()
    };
    let _ = playlists.take_save();
    assert!(playlists.move_map(i, 0, 2));
    assert_eq!(order(&playlists), ["s/b.osu", "s/c.osu", "s/a.osu"]);
    assert!(playlists.is_dirty());
    assert!(playlists.move_map(i, 2, 0));
    assert_eq!(order(&playlists), ["s/a.osu", "s/b.osu", "s/c.osu"]);
    // A place outside, or a missing playlist, changes nothing.
    assert!(!playlists.move_map(i, 0, 3));
    assert!(!playlists.move_map(i, 3, 0));
    assert!(!playlists.move_map(9, 0, 1));
    // Moving to the same place is not a change.
    let _ = playlists.take_save();
    assert!(playlists.move_map(i, 1, 1));
    assert!(!playlists.is_dirty());
}
