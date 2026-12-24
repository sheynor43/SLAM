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
    assert!(matches!(finish_in(&dirs), Some(Report::Failed(_))));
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
    assert_eq!(finish_in(&usual), Some(Report::Moved(back)));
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
