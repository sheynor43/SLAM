use super::*;

/// A folder of its own for a test, deleted with it.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("slam-move-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Temp(fs::canonicalize(dir).unwrap())
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.0.join(path)).ok()
    }

    /// The settings and the data in one folder, as on Windows.
    fn dirs(&self) -> Dirs {
        Dirs {
            config: self.0.join("old"),
            data: self.0.join("old"),
            portable: false,
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn filled(name: &str) -> Temp {
    let temp = Temp::new(name);
    temp.write("old/slam.toml", "settings");
    temp.write("old/scores/a.json", "score");
    temp.write("old/replays/deep/b.osr", "replay");
    fs::create_dir_all(temp.0.join("old/empty")).unwrap();
    fs::create_dir_all(temp.0.join("disk")).unwrap();
    temp
}

#[test]
fn the_installed_game_stays_where_its_shortcuts_find_it() {
    let temp = filled("installed");
    temp.write("old/app/SLAM.AppImage", "game");
    temp.write("old/installs.json", "[]");
    let dirs = temp.dirs();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    assert_eq!(finish_in(&dirs), Some(Report::Moved(to)));
    assert_eq!(temp.read("old/app/SLAM.AppImage").as_deref(), Some("game"));
    assert_eq!(temp.read("old/installs.json").as_deref(), Some("[]"));
    assert!(!temp.0.join("disk/app").exists());
    assert_eq!(temp.read("disk/scores/a.json").as_deref(), Some("score"));
}

#[test]
fn a_move_copies_switches_and_then_deletes_the_old_files() {
    let temp = filled("whole");
    let dirs = temp.dirs();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    // Until the next start all is where it was.
    assert_eq!(temp.read("old/scores/a.json").as_deref(), Some("score"));
    assert_eq!(read_pointer(&dirs), None);
    // The game went on: a new score, a longer one.
    temp.write("old/scores/c.json", "later");
    temp.write("old/scores/a.json", "score and more");

    assert_eq!(finish_in(&dirs), Some(Report::Moved(to.clone())));
    assert_eq!(read_pointer(&dirs), Some(to));
    for (path, text) in [
        ("scores/a.json", "score and more"),
        ("scores/c.json", "later"),
        ("replays/deep/b.osr", "replay"),
    ] {
        assert_eq!(temp.read(&format!("disk/{path}")).as_deref(), Some(text));
        assert_eq!(temp.read(&format!("old/{path}")), None);
    }
    assert!(temp.0.join("disk/empty").is_dir());
    assert!(!temp.0.join("old/scores").exists());
    // The settings stay, with the pointer.
    assert_eq!(temp.read("old/slam.toml").as_deref(), Some("settings"));
    assert_eq!(temp.read("disk/slam.toml"), None);
    assert_eq!(finish_in(&dirs), None, "once");
}

#[test]
fn a_failed_copy_leaves_the_data_and_cleans_up_after_itself() {
    let temp = filled("failed");
    let dirs = temp.dirs();
    // A file stands where a folder has to go.
    let to = temp.0.join("disk/slam");
    temp.write("disk/slam/scores", "in the way");
    assert!(begin(&dirs, &to, &|_| {}).is_err());
    assert_eq!(temp.read("old/scores/a.json").as_deref(), Some("score"));
    assert_eq!(finish_in(&dirs), None, "nothing is pending");
}

#[test]
fn a_new_folder_gone_before_the_start_keeps_the_old_one() {
    let temp = filled("gone");
    let dirs = temp.dirs();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    fs::rename(temp.0.join("disk"), temp.0.join("unplugged")).unwrap();
    assert!(matches!(finish_in(&dirs), Some(Report::Gone(_))));
    assert_eq!(read_pointer(&dirs), None);
    assert_eq!(temp.read("old/scores/a.json").as_deref(), Some("score"));
}

#[test]
fn stopped_after_the_switch_only_the_old_files_are_left_to_delete() {
    let temp = filled("stopped");
    let dirs = temp.dirs();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    write(&dirs.config.join(POINTER), to.to_str().unwrap().as_bytes()).unwrap();
    // Not in the new folder: it must not be deleted.
    temp.write("old/scores/only-here.json", "x");
    assert_eq!(finish_in(&dirs), Some(Report::Moved(to)));
    assert_eq!(temp.read("old/scores/a.json"), None);
    assert_eq!(temp.read("old/scores/only-here.json").as_deref(), Some("x"));
}

#[test]
fn it_can_go_back_to_the_usual_folder() {
    let temp = filled("back");
    let usual = temp.dirs();
    let away = plan(&usual, &temp.0.join("disk")).unwrap();
    begin(&usual, &away, &|_| {}).unwrap();
    finish_in(&usual).unwrap();
    let moved = Dirs {
        data: away,
        ..usual.clone()
    };
    // Its settings do not make it taken; its name is not the game's, but it is free.
    let back = plan(&moved, &usual.data).unwrap();
    assert_eq!(back, usual.data);
    begin(&moved, &back, &|_| {}).unwrap();
    assert!(usual.config.join(POINTER).exists());
    assert_eq!(finish_in(&usual), Some(Report::Moved(back)));
    // Back in the usual folder there is no pointer, not one naming that folder.
    assert!(!usual.config.join(POINTER).exists());
    assert_eq!(read_pointer(&usual), None);
    assert_eq!(temp.read("old/scores/a.json").as_deref(), Some("score"));
    assert_eq!(temp.read("old/slam.toml").as_deref(), Some("settings"));
}

#[test]
fn folders_that_cannot_take_it_are_refused() {
    let temp = filled("refused");
    let dirs = temp.dirs();
    let refused = |picked: &str| plan(&dirs, &temp.0.join(picked)).unwrap_err();
    assert_eq!(refused("old"), Refusal::Same);
    assert_eq!(refused("old/replays"), Refusal::Same);
    // A folder with other things gets one of the game's own in it.
    temp.write("games/other.txt", "x");
    let own = plan(&dirs, &temp.0.join("games")).unwrap();
    assert_eq!(own.parent(), Some(&*temp.0.join("games")));
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("something"), "x").unwrap();
    assert_eq!(refused("games"), Refusal::Taken);
    let portable = Dirs {
        portable: true,
        ..temp.dirs()
    };
    assert_eq!(
        plan(&portable, &temp.0.join("disk")),
        Err(Refusal::Portable)
    );
}

#[cfg(unix)]
#[test]
fn a_link_moves_as_a_link_and_what_it_points_at_stays() {
    let temp = filled("link");
    let dirs = temp.dirs();
    temp.write("elsewhere/mine.osr", "mine");
    std::os::unix::fs::symlink(temp.0.join("elsewhere"), temp.0.join("old/linked")).unwrap();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    finish_in(&dirs).unwrap();
    assert_eq!(temp.read("elsewhere/mine.osr").as_deref(), Some("mine"));
    assert_eq!(temp.read("disk/linked/mine.osr").as_deref(), Some("mine"));
    assert!(!temp.0.join("old/linked").exists());
}

#[test]
fn a_file_changed_without_its_size_is_copied_again() {
    let temp = filled("same-size");
    let dirs = temp.dirs();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    temp.write("old/scores/a.json", "SCORE");
    // The copy looks newer than the original.
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let copy = fs::File::options()
        .write(true)
        .open(to.join("scores/a.json"))
        .unwrap();
    copy.set_modified(later).unwrap();
    finish_in(&dirs).unwrap();
    assert_eq!(temp.read("disk/scores/a.json").as_deref(), Some("SCORE"));
}

#[test]
fn what_was_deleted_meanwhile_does_not_come_back() {
    let temp = filled("deleted");
    let dirs = temp.dirs();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    fs::remove_dir_all(temp.0.join("old/replays")).unwrap();
    finish_in(&dirs).unwrap();
    assert!(!temp.0.join("disk/replays").exists());
    assert_eq!(temp.read("disk/scores/a.json").as_deref(), Some("score"));
}

#[test]
fn the_players_own_files_in_the_new_folder_are_never_touched() {
    let temp = filled("theirs");
    let dirs = temp.dirs();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    temp.write("disk/notes.txt", "theirs");
    temp.write("disk/scores/z.json", "theirs");
    // One in the way of a file that comes later stops the move.
    temp.write("disk/scores/new.json", "theirs");
    temp.write("old/scores/new.json", "ours");
    assert!(matches!(finish_in(&dirs), Some(Report::Failed(_))));
    for path in ["notes.txt", "scores/z.json", "scores/new.json"] {
        assert_eq!(
            temp.read(&format!("disk/{path}")).as_deref(),
            Some("theirs")
        );
    }
    // The copy itself is gone, and the data is where it was.
    assert_eq!(temp.read("disk/scores/a.json"), None);
    assert_eq!(temp.read("old/scores/a.json").as_deref(), Some("score"));
    assert_eq!(read_pointer(&dirs), None);
}

#[test]
fn a_songs_folder_in_the_data_is_followed() {
    let temp = filled("songs");
    let dirs = temp.dirs();
    temp.write("old/Songs/1/map.osu", "map");
    let mut settings = crate::settings::Settings::default();
    settings.paths.songs = Some(dirs.data.join("Songs"));
    crate::settings::save(&dirs.settings_file(), &settings).unwrap();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    finish_in(&dirs).unwrap();
    let songs = crate::settings::load(&dirs.settings_file())
        .settings
        .paths
        .songs;
    assert_eq!(songs, Some(to.join("Songs")));
    assert_eq!(temp.read("disk/Songs/1/map.osu").as_deref(), Some("map"));
}

#[cfg(unix)]
#[test]
fn links_within_the_data_point_at_its_new_place() {
    use std::os::unix::fs::symlink;
    let temp = filled("inner");
    let dirs = temp.dirs();
    symlink("a.json", temp.0.join("old/scores/latest")).unwrap();
    symlink(temp.0.join("old/scores"), temp.0.join("old/whole")).unwrap();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    finish_in(&dirs).unwrap();
    assert_eq!(temp.read("disk/scores/latest").as_deref(), Some("score"));
    assert_eq!(temp.read("disk/whole/a.json").as_deref(), Some("score"));
}

#[test]
fn a_folder_with_a_space_at_its_end_is_found_again() {
    if cfg!(windows) {
        return;
    }
    let temp = filled("space");
    let dirs = temp.dirs();
    fs::create_dir_all(temp.0.join("disk ")).unwrap();
    let to = plan(&dirs, &temp.0.join("disk ")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    finish_in(&dirs).unwrap();
    assert_eq!(read_pointer(&dirs), Some(to));
}

#[cfg(unix)]
#[test]
fn a_link_put_in_the_new_folder_is_not_followed() {
    let temp = filled("swapped");
    let dirs = temp.dirs();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    // The copy of a folder gives way to a link to one of the player's.
    temp.write("mine/a.json", "mine");
    fs::remove_dir_all(to.join("scores")).unwrap();
    std::os::unix::fs::symlink(temp.0.join("mine"), to.join("scores")).unwrap();
    fs::remove_file(temp.0.join("old/scores/a.json")).unwrap();
    temp.write("old/scores/b.json", "new");
    let _ = finish_in(&dirs);
    assert_eq!(temp.read("mine/a.json").as_deref(), Some("mine"));
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_data_leads_where_it_led() {
    use std::os::unix::fs::symlink;
    let temp = filled("outer");
    let dirs = temp.dirs();
    temp.write("drive/library/x", "");
    temp.write("drive/songs/map", "map");
    symlink(temp.0.join("drive/library"), temp.0.join("alias")).unwrap();
    // `alias/..` is the drive, whatever the words say.
    symlink("../alias/../songs", temp.0.join("old/songs")).unwrap();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    finish_in(&dirs).unwrap();
    assert_eq!(temp.read("disk/songs/map").as_deref(), Some("map"));
}

#[test]
fn stopped_while_finishing_it_goes_on_with_what_was_new() {
    let temp = filled("again");
    let dirs = temp.dirs();
    let to = plan(&dirs, &temp.0.join("disk")).unwrap();
    begin(&dirs, &to, &|_| {}).unwrap();
    temp.write("old/scores/new.json", "new score");
    // The first try got as far as half of the new file.
    let mut pending = Pending::read(&dirs.config.join(PENDING)).unwrap();
    pending.made.insert("scores/new.json".into());
    pending.write(&dirs.config.join(PENDING)).unwrap();
    temp.write("disk/scores/new.json", "new");
    assert_eq!(finish_in(&dirs), Some(Report::Moved(to)));
    assert_eq!(
        temp.read("disk/scores/new.json").as_deref(),
        Some("new score")
    );
}

/// The data away in `disk`, and a move back to the usual folder begun but not finished.
fn back_begun(name: &str) -> (Temp, Dirs) {
    let temp = filled(name);
    let usual = temp.dirs();
    let away = plan(&usual, &temp.0.join("disk")).unwrap();
    begin(&usual, &away, &|_| {}).unwrap();
    finish_in(&usual).unwrap();
    let moved = Dirs {
        data: away,
        ..usual.clone()
    };
    let back = plan(&moved, &usual.data).unwrap();
    begin(&moved, &back, &|_| {}).unwrap();
    (temp, usual)
}

#[test]
fn stopped_after_going_back_only_the_old_files_are_left_to_delete() {
    let (temp, usual) = back_begun("back-resume");
    // The switch was done (the pointer is gone), the old files were not deleted yet.
    let mut pending = Pending::read(&usual.config.join(PENDING)).unwrap();
    switch(&usual, &mut pending).unwrap();
    assert!(!usual.config.join(POINTER).exists());
    assert!(temp.read("disk/scores/a.json").is_some());
    assert!(matches!(finish_in(&usual), Some(Report::Moved(_))));
    assert_eq!(temp.read("disk/scores/a.json"), None);
    assert_eq!(temp.read("old/scores/a.json").as_deref(), Some("score"));
}

#[test]
fn a_pointer_still_in_place_repeats_the_switch_and_deletes_nothing_before() {
    let (temp, usual) = back_begun("back-repeat");
    assert!(usual.config.join(POINTER).exists());
    assert!(temp.read("disk/scores/a.json").is_some());
    assert!(matches!(finish_in(&usual), Some(Report::Moved(_))));
    assert!(!usual.config.join(POINTER).exists());
    assert_eq!(temp.read("old/scores/a.json").as_deref(), Some("score"));
    assert_eq!(temp.read("disk/scores/a.json"), None);
}

#[test]
fn a_pointer_naming_the_usual_folder_from_an_earlier_version_counts_as_switched() {
    let (temp, usual) = back_begun("back-compat");
    // Switched by the earlier version: its pointer names the usual folder itself. Something
    // only in the usual folder must not be taken for deleted in the old one.
    temp.write("old/scores/only-here.json", "x");
    let pointer = usual.config.join(POINTER);
    write(&pointer, usual.data.to_str().unwrap().as_bytes()).unwrap();
    assert!(matches!(finish_in(&usual), Some(Report::Moved(_))));
    assert!(!pointer.exists());
    assert_eq!(temp.read("old/scores/a.json").as_deref(), Some("score"));
    assert_eq!(temp.read("old/scores/only-here.json").as_deref(), Some("x"));
}

#[test]
fn an_unreadable_pointer_is_not_a_pointer_that_is_gone() {
    let (temp, usual) = back_begun("back-unreadable");
    // Not readable as a file, but there: the old files must stay.
    let pointer = usual.config.join(POINTER);
    fs::remove_file(&pointer).unwrap();
    fs::create_dir(&pointer).unwrap();
    assert!(!matches!(finish_in(&usual), Some(Report::Moved(_))));
    assert!(temp.read("disk/scores/a.json").is_some());
}
